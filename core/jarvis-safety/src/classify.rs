//! Risk classification: what could go wrong if an action ran unattended.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use jarvis_proto::{
    Action, CompactScreen, Direction, Element, HiddenBy, Point, RiskCategory, Role, Tier, ToolSpec,
};

use crate::gestures::{drag_gesture, finger_direction, GestureKind};
use crate::norm::{intruder_of, is_bidi_control, is_thin_space, Intruder};
use crate::phrases::{
    action_tables, covers_all, in_app, match_label, match_label_read, match_tokens, match_whole,
    max_risk, severity, sf_symbol_risk, Categories, LabelRisk, Phrase, RuleTarget, ACTION_PHRASES,
    APP_RULES, CALLS_NOBODY_PHRASES, CLOSES_A_CHOICE_PHRASES, COMPOSE_FIELD_PHRASES,
    CONTEXT_PHRASES, CREDENTIAL_FIELD_PHRASES, NAVIGATION_PHRASES, PRICE_VERB_PHRASES,
    SETTINGS_ACTION_PHRASES, SETTINGS_BUNDLE_ID, SETTINGS_CONTEXT_PHRASES, SHARE_SAFE_PHRASES,
    SIGN_IN_PHRASES, WHOLE_LABEL_PHRASES,
};
use crate::redact::contains_secret;
use crate::sets::{any_units, hard_words, match_sets_whole, match_units, whole_units, with_units};
use crate::text::{
    bounded, has_foreign_word, has_non_english_letters, label_is_unreadable, tokens, CURRENCY_WORDS,
};
use crate::validate::{looks_like_url, url_scheme};
use crate::words::Words;
use jarvis_proto::SPRINGBOARD_BUNDLE_ID;

/// "Many controls" under one `tap_point` or on one drag's path. The elements are filtered to
/// the ones that matter (controls that react to the drag, pressable elements under the
/// point). Review pass 31 (M2): it no longer limits what is classified — every such control
/// is (it was the 32 smallest, so a denied "Delete account" under 33 decoys became a
/// question naming a decoy); each costs O(1) beyond its own label, the screen's context
/// being read once per reader. Above this many, the result is at least [`UNREADABLE_RISK`],
/// the question says how many controls are there and names the riskiest found, and it is
/// asked phone only (`many_controls`).
pub(crate) const MAX_SCANNED_CONTROLS: usize = 32;

/// Category for a tap the phrase net cannot read (unknown script or language, oversized
/// label, unknown symbol name, no label at all) and for a tool call without a spec. It
/// ranks below every definite signal, so a known trash symbol or a checkout screen still
/// wins.
pub(crate) const UNREADABLE_RISK: RiskCategory = RiskCategory::Unverified;

/// Review pass 36 (F8): the longest label or value of a control that is classified by its
/// words. A pressable control whose label or value is longer is `Unverified` without its
/// words being read: asked, never truncated and trusted (review pass 37: tabs and keys too;
/// a 600-character tab ending in `De1ete` was read truncated and allowed). Basis:
/// the longest label of any real tree in the repository (106 trees) is 383 characters (a
/// Spotlight result `Cell`); the longest `Button` label is 102 (a lock-screen
/// notification).
pub(crate) const MAX_CONTROL_LABEL_CHARS: usize = 512;

/// Most string arguments of one tool call that are read.
pub(crate) const MAX_TOOL_STRINGS: usize = 64;

/// Classifies `action` on `screen`.
///
/// * `CallTool` uses the tool's declared risk, raised if the tool's *name* reads as risky
///   (`delete_event`). Shortcut-tier tools (or tools whose name or arguments mention a
///   shortcut) also have their string arguments read (`run_shortcut {name: "Delete All
///   Photos"}` is `Delete`); URL arguments are classified like `OpenUrl`. Without a spec
///   the call is `Unverified` at least (and `evaluate` denies it).
/// * Taps and long presses read the target's label (and value, for non-inputs) through the
///   phrase tables, with app-specific rows (`APP_PHRASES`) and rules (`APP_RULES`: whoever
///   stands on a control of Phone or FaceTime and phone numbers are `Call`, Home tiles operate
///   accessories, Settings/Control Center switches). Generic
///   confirmations ("OK", "Continue"), unlabeled buttons and unknown SF Symbol names take
///   on the riskiest signal elsewhere on the screen (prices, "Delete 3 photos?", a Send
///   button). A price in a button label is at least a `Purchase` (a list or product row
///   that only names an item and its price is not: it opens the item); "Book"/"Order"/"Get"
///   with a price on screen is a `Purchase`. On a checkout screen (a price plus payment
///   wording such as "Total" or "Card ending"), every pressable element that is not
///   plainly navigation is a `Payment`. Rows of a share sheet (a screen with AirDrop, but
///   not one of Settings, where that is a setting) send.
///   "Save" on an account or settings screen is `AccountChange`. An element whose label the
///   tables cannot read (see `label_is_unreadable` and `label_is_foreign`) is at least
///   `Unverified`, whatever its role (review pass 41: tabs, keys, texts and images too; a
///   long free-text row is content), and so is a pressable one that is unlabeled or named by
///   an unknown SF Symbol.
/// * `Type` is `Credential` for secure fields, credential-labelled fields or secret-looking
///   text; with `submit` it also takes the compose field's, the keyboard Return key's and
///   the screen's risk, so Return in a message field next to a Send button is
///   `SendMessage`, and a typed `tel:` URL is classified like `OpenUrl`.
/// * `TapPoint` takes the riskiest pressable element under the point, or the screen
///   context when only text or nothing is there.
/// * Swipes and scrolls are classified by the drag the runner will really make (the same
///   path `gestures::gesture` computes for the command). A swipe is read like a tap of its
///   element (with context); a sideways swipe on a cell or button row is at least `Delete`
///   (full swipes trigger the destructive action). A scroll is the same finger movement in
///   the opposite direction, so a sideways scroll, or any scroll whose element is itself an
///   adjustable control (slider, switch, picker, stepper), is classified exactly like the
///   swipe it becomes. Every gesture, with or without an element, also takes the risk of
///   the enabled controls its path crosses that react to such a drag (see
///   [`reacts_to_drag`]): a sideways drag across a "Slide to pay" slider on a checkout is
///   `Payment`. A plain vertical scroll of a list, or a swipe across empty space or plain
///   text, stays `None`.
/// * `OpenUrl` to `tel:`/`facetime:` is `Call` (thirteenth review: the gate raises a link
///   the owner did not give to at least `SendMessage`, see `evaluate_owned`).
/// * Everything else is `None`. An element index that does not exist falls back to the
///   screen context (and is rejected by `validate_action` anyway).
///
/// What it reads is the screen as it is drawn; a control that hides a character inside a word is
/// at least [`UNREADABLE_RISK`] ([`crate::unseen`]).
pub fn classify(action: &Action, screen: &CompactScreen, tool: Option<&ToolSpec>) -> RiskCategory {
    let hidden = crate::unseen::hidden_risk(action, screen);
    crate::unseen::as_judged!(screen);
    max_risk(hidden, classify_drawn(action, screen, tool))
}

fn classify_drawn(
    action: &Action,
    screen: &CompactScreen,
    tool: Option<&ToolSpec>,
) -> RiskCategory {
    let r = Reader::new(screen);
    match action {
        Action::Tap { element } | Action::LongPress { element, .. } => match screen.get(*element) {
            Some(el) => element_risk(el, &r),
            None => r.context(None).risk,
        },
        Action::Type {
            element,
            text,
            submit,
        } => type_risk(*element, text, *submit, &r),
        Action::Swipe { direction, element } => {
            gesture_risk(GestureKind::Swipe, *direction, *element, &r)
        }
        Action::Scroll { direction, element } => {
            gesture_risk(GestureKind::Scroll, *direction, *element, &r)
        }
        Action::TapPoint { x, y } => tap_point_in(*x, *y, &r).0,
        Action::OpenUrl { url } => url_risk(url),
        Action::CallTool { name, args } => tool_risk(name, args, tool),
        Action::Clear { .. }
        | Action::PressHome
        | Action::OpenApp { .. }
        | Action::Wait { .. }
        | Action::AskUser { .. }
        | Action::Look
        | Action::Done { .. }
        | Action::Fail { .. } => RiskCategory::None,
    }
}

/// Risk of opening `url`: calls are `Call`, everything else `None` (schemes are policed
/// by `validate_action`). URLs in tool arguments and typed text, and a link the owner gave.
pub(crate) fn url_risk(url: &str) -> RiskCategory {
    match url_scheme(url.trim()).as_deref() {
        Some("tel" | "telprompt" | "facetime" | "facetime-audio") => RiskCategory::Call,
        _ => RiskCategory::None,
    }
}

/// Collects up to [`MAX_TOOL_STRINGS`] string values from a JSON value, depth-first.
pub(crate) fn tool_strings(v: &serde_json::Value, out: &mut Vec<String>) {
    if out.len() >= MAX_TOOL_STRINGS {
        return;
    }
    match v {
        serde_json::Value::String(s) => out.push(s.clone()),
        serde_json::Value::Array(items) => items.iter().for_each(|i| tool_strings(i, out)),
        serde_json::Value::Object(map) => map.values().for_each(|i| tool_strings(i, out)),
        _ => {}
    }
}

/// Sixteenth review (F7): every value of a tool call's arguments as text, for the owner's-words
/// rule: strings as they are, numbers rendered as written (`482913`, `0.5`), and the keys of
/// nested objects. Booleans carry one bit of a declared parameter and no text: they are not
/// collected. Fail closed: no declared default exists to excuse a number, so a number the
/// owner did not write asks. Depth-first, at most [`MAX_TOOL_STRINGS`] values.
pub(crate) fn tool_texts(v: &serde_json::Value, out: &mut Vec<String>) {
    if out.len() >= MAX_TOOL_STRINGS {
        return;
    }
    match v {
        serde_json::Value::String(s) => out.push(s.clone()),
        serde_json::Value::Number(n) => out.push(n.to_string()),
        serde_json::Value::Array(items) => items.iter().for_each(|i| tool_texts(i, out)),
        serde_json::Value::Object(map) => {
            for (k, i) in map {
                out.push(k.clone());
                tool_texts(i, out);
            }
        }
        _ => {}
    }
}

/// Whether `text` mentions a shortcut (`run_shortcut`, "Shortcuts").
fn mentions_shortcut(text: &str) -> bool {
    tokens(&bounded(text))
        .iter()
        .any(|t| t == "shortcut" || t == "shortcuts")
}

/// Risk of calling a tool.
fn tool_risk(name: &str, args: &serde_json::Value, tool: Option<&ToolSpec>) -> RiskCategory {
    let mut strings = Vec::new();
    tool_strings(args, &mut strings);
    let read = |s: &str| {
        max_risk(
            match_label(s, &[ACTION_PHRASES]).category,
            crate::lang::risk_of(s, ""),
        )
    };
    let mut risk = read(name);
    let shortcut = tool.is_some_and(|t| t.tier == Tier::Shortcut)
        || mentions_shortcut(name)
        || strings.iter().any(|s| mentions_shortcut(s));
    for s in &strings {
        if shortcut {
            risk = max_risk(risk, read(s));
        }
        if looks_like_url(s) {
            risk = max_risk(risk, url_risk(s));
        }
    }
    match tool {
        Some(spec) => max_risk(spec.risk, risk),
        None => max_risk(risk, UNREADABLE_RISK),
    }
}

/// The text an element shows, bounded: its label, plus its value unless it is a text input
/// (whose value is user content, not a description of what the element does).
pub(crate) fn element_text(el: &Element) -> String {
    match (&el.value, el.role.is_text_input()) {
        (Some(v), false) if !v.is_empty() => format!("{} {}", bounded(&el.label), bounded(v)),
        _ => bounded(&el.label).into_owned(),
    }
}

/// Whether the element is something that is pressed rather than read or typed into.
pub(crate) fn is_pressable(role: &Role) -> bool {
    !role.is_text_input() && !matches!(role, Role::StaticText | Role::Image)
}

/// Whether any phrase of `table` matches `toks` (even a `None` row).
fn matches_any(toks: &[String], table: &[Phrase]) -> bool {
    crate::phrases::any_tokens(toks, table)
}

/// True when the text contains a phone-number-like run: 7–15 digits joined by spaces (thin
/// ones too), dashes, dots, parentheses or a leading `+`.
fn has_phone_number(text: &str) -> bool {
    let mut digits = 0usize;
    for c in text
        .chars()
        .map(crate::text::fold_digit)
        .chain(std::iter::once('x'))
    {
        if c.is_ascii_digit() {
            digits += 1;
        } else if matches!(c, ' ' | '-' | '.' | '(' | ')' | '+' | '\u{a0}')
            || is_thin_space(c)
            || is_bidi_control(c)
        {
            continue;
        } else {
            if (7..=15).contains(&digits) {
                return true;
            }
            digits = 0;
        }
    }
    false
}

/// What the rest of the screen says, gathered in one pass.
#[derive(Debug, Default)]
pub(crate) struct Context {
    /// The riskiest signal: risky labels, explanatory text, prices (as `Payment`).
    pub risk: RiskCategory,
    /// A price is shown.
    pub money: bool,
    /// Payment wording is shown ("Total", "Card ending", a Pay button).
    pub payment_words: bool,
    /// Purchase wording is shown ("In-App Purchases", "Subscription").
    pub purchase_words: bool,
    /// The screen is a share sheet (it offers AirDrop).
    pub share_sheet: bool,
    /// The screen reads like an account or settings page.
    pub settings_words: bool,
    /// Payment wording only the tables of other languages read ([`crate::lang`]).
    pub foreign_payment: bool,
    /// A price only they read ("Rp 129.000").
    pub foreign_price: bool,
    /// Those tables gave some text a riskier category than its English reading.
    pub foreign_risk: bool,
    /// The riskiest signal of the page behind a sheet, which counts for a control whose own
    /// words say nothing, and whether the sheet only asks something ([`HiddenBy::Question`]).
    pub beyond: (RiskCategory, bool),
}

impl Context {
    /// What a control takes on whose own words say nothing: "Yes", "OK", no name at all.
    /// `closes`: it is no answer, only the way out of a sheet with something to choose on it.
    fn around(&self, closes: bool) -> RiskCategory {
        match self.beyond {
            (_, false) if closes => self.risk,
            (beyond, _) => max_risk(self.risk, beyond),
        }
    }
}

/// What one element contributes to the [`Context`] of a decision.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Signal {
    /// Its phrase-table category (an amount reads as `Payment`).
    pub risk: RiskCategory,
    /// It shows a price.
    pub money: bool,
    /// Payment wording.
    pub payment_words: bool,
    /// Purchase wording.
    pub purchase_words: bool,
    /// It offers AirDrop (share sheet).
    pub share_sheet: bool,
    /// Account or settings wording.
    pub settings_words: bool,
    /// Payment wording of another language ([`crate::lang::with_signal`]).
    pub foreign_payment: bool,
    /// A price in a currency of another language.
    pub foreign_price: bool,
    /// Its category is one only another language's table gives it.
    pub foreign_risk: bool,
}

/// The tables context is read with on `screen`.
fn context_tables(screen: &CompactScreen) -> Vec<&'static [Phrase]> {
    let mut tables: Vec<&[Phrase]> = action_tables(&screen.app_bundle_id);
    tables.push(CONTEXT_PHRASES);
    tables
}

/// What `el` contributes to the context of a decision, from its text and the text's tokens.
fn signal_with(el: &Element, text: &str, toks: &[String], tables: &[&[Phrase]]) -> Signal {
    let cat = match_tokens(toks, tables).category;
    let money = crate::text::has_money_in(text, Some(toks));
    Signal {
        risk: if money {
            max_risk(cat, RiskCategory::Payment)
        } else {
            cat
        },
        money,
        payment_words: cat == RiskCategory::Payment,
        purchase_words: matches!(cat, RiskCategory::Purchase | RiskCategory::Payment),
        // The row's whole label, as the flow rules read it: Apple's own text on Settings >
        // General ("… CarPlay, AirDrop, and more.") made every row there, even Back, ask
        // "Send message".
        share_sheet: crate::flow::airdrop_label(&el.label),
        settings_words: match_tokens(toks, &[SETTINGS_CONTEXT_PHRASES]).category
            != RiskCategory::None,
        foreign_payment: false,
        foreign_price: false,
        foreign_risk: false,
    }
}

/// Most risk levels (see `severity`): one counter each.
const RISK_LEVELS: usize = 16;

/// Every element's [`Signal`] on a screen, counted, so the context of a decision "apart
/// from element N" is the whole count minus that one element's signal: one pass over the
/// screen per classification, however many controls are evaluated.
#[derive(Debug, Default, Clone)]
struct Tally {
    risks: [u32; RISK_LEVELS],
    money: u32,
    payment_words: u32,
    purchase_words: u32,
    share_sheet: u32,
    settings_words: u32,
    foreign_payment: u32,
    foreign_price: u32,
    foreign_risk: u32,
}

fn level(c: RiskCategory) -> usize {
    usize::from(severity(c)).min(RISK_LEVELS - 1)
}

impl Tally {
    fn add(&mut self, s: Signal) {
        if let Some(n) = self.risks.get_mut(level(s.risk)) {
            *n = n.saturating_add(1);
        }
        self.money = self.money.saturating_add(u32::from(s.money));
        self.payment_words = self
            .payment_words
            .saturating_add(u32::from(s.payment_words));
        self.purchase_words = self
            .purchase_words
            .saturating_add(u32::from(s.purchase_words));
        self.share_sheet = self.share_sheet.saturating_add(u32::from(s.share_sheet));
        self.settings_words = self
            .settings_words
            .saturating_add(u32::from(s.settings_words));
        self.foreign_payment = self
            .foreign_payment
            .saturating_add(u32::from(s.foreign_payment));
        self.foreign_price = self
            .foreign_price
            .saturating_add(u32::from(s.foreign_price));
        self.foreign_risk = self.foreign_risk.saturating_add(u32::from(s.foreign_risk));
    }

    /// The context these counts give once `minus` (one element's signal) is taken out.
    fn without(&self, minus: Signal) -> Context {
        let left = |n: u32, flag: bool| n.saturating_sub(u32::from(flag)) > 0;
        let out_level = level(minus.risk);
        let risk = (0..RISK_LEVELS)
            .rev()
            .find(|&l| {
                let n = self.risks.get(l).copied().unwrap_or(0);
                left(n, l == out_level)
            })
            .and_then(|l| RiskCategory::ALL.iter().copied().find(|c| level(*c) == l))
            .unwrap_or(RiskCategory::None);
        Context {
            risk,
            money: left(self.money, minus.money),
            payment_words: left(self.payment_words, minus.payment_words),
            purchase_words: left(self.purchase_words, minus.purchase_words),
            share_sheet: left(self.share_sheet, minus.share_sheet),
            settings_words: left(self.settings_words, minus.settings_words),
            foreign_payment: left(self.foreign_payment, minus.foreign_payment),
            foreign_price: left(self.foreign_price, minus.foreign_price),
            foreign_risk: left(self.foreign_risk, minus.foreign_risk),
            beyond: (RiskCategory::None, false),
        }
    }
}

/// One classification's view of a screen: the context tables, and what is costly to work
/// out and needed by many controls (the screen's [`Tally`], the cells and buttons that sit
/// beside a sibling), computed at most once.
pub(crate) struct Reader<'a> {
    pub screen: &'a CompactScreen,
    tables: Vec<&'static [Phrase]>,
    tally: OnceCell<Tally>,
    /// Per element index, its first position in `screen.elements` and how many share it.
    positions: OnceCell<HashMap<u32, (usize, usize)>>,
    beside: OnceCell<BTreeSet<u32>>,
    stacked: OnceCell<HashMap<CardKey, bool>>,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(screen: &'a CompactScreen) -> Self {
        Reader {
            screen,
            tables: context_tables(screen),
            tally: OnceCell::new(),
            positions: OnceCell::new(),
            beside: OnceCell::new(),
            stacked: OnceCell::new(),
        }
    }

    /// Reads the screen apart from element `exclude`. Keyboard keys are ignored. Every
    /// element is read: the context only ever grows (the riskiest signal, flags that are
    /// set), so there is no window a page could push a price or a warning out of with
    /// padding. The whole screen is read once per [`Reader`]; excluding an element takes
    /// its own signal out of the counts.
    pub(crate) fn context(&self, exclude: Option<u32>) -> Context {
        Context {
            beyond: self.beyond(),
            ..self.listed_context(exclude)
        }
    }

    /// [`Context::beyond`], read once per look.
    fn beyond(&self) -> (RiskCategory, bool) {
        if self.screen.cues.hidden.is_empty() {
            return (RiskCategory::None, false);
        }
        if let Some(known) = look_get(self.screen, |c| c.beyond).flatten() {
            return known;
        }
        let riskiest = |by| {
            self.hidden(by)
                .fold(RiskCategory::None, |risk, s| max_risk(risk, s.risk))
        };
        let beyond = match riskiest(HiddenBy::Question) {
            RiskCategory::None => (riskiest(HiddenBy::Sheet), false),
            asked => (asked, true),
        };
        look_put(self.screen, |c| c.beyond = Some(beyond));
        beyond
    }

    /// The signals of what is on the screen but not listed, hidden by `by`.
    fn hidden(&self, by: HiddenBy) -> impl Iterator<Item = Signal> + '_ {
        let hidden = self.screen.cues.hidden.iter();
        hidden.filter(move |h| h.by == by).map(|h| {
            self.signal(&Element {
                index: 0,
                role: h.role.clone(),
                label: h.label.clone(),
                value: h.value.clone(),
                placeholder: None,
                frame: Default::default(),
                enabled: true,
                focused: false,
                selected: false,
                secure: false,
                fingerprint: 0,
            })
        })
    }

    fn listed_context(&self, exclude: Option<u32>) -> Context {
        let tally = self.tally.get_or_init(|| {
            // Review pass 36 (F8): read once per look (every reader of the screen the gate
            // is deciding on shares it).
            if let Some(t) = look_get(self.screen, |c| c.tally.clone()).flatten() {
                return t;
            }
            // Review pass 39: each element's signal is kept (excluding one takes its own
            // out without reading it again), its tokens shared with its own reading.
            let mut t = Tally::default();
            let signals: Vec<Signal> = self
                .screen
                .elements
                .iter()
                .map(|el| {
                    let sig = self.signal(el);
                    t.add(sig);
                    sig
                })
                .collect();
            // What the keyboard covers is on the page as before (HID-6).
            self.hidden(HiddenBy::Keyboard).for_each(|s| t.add(s));
            look_put(self.screen, |c| {
                c.tally = Some(t.clone());
                c.signals = Some(std::rc::Rc::new(signals));
            });
            t
        });
        // Every element with that index (indices are unique on a compacted screen). Review
        // pass 31 (M2): found through a per-reader map, so excluding one element costs O(1)
        // and classifying every control under a point or on a path stays linear.
        let Some(exclude) = exclude else {
            return tally.without(Signal::default());
        };
        let positions = self.positions.get_or_init(|| {
            let mut m: HashMap<u32, (usize, usize)> = HashMap::new();
            for (k, el) in self.screen.elements.iter().enumerate() {
                m.entry(el.index).or_insert((k, 0)).1 += 1;
            }
            m
        });
        let (minus, excluded) = match positions.get(&exclude) {
            None => (Signal::default(), 0),
            Some(&(k, n)) => (
                look_get(self.screen, |c| {
                    c.signals.as_ref().and_then(|v| v.get(k).copied())
                })
                .flatten()
                .or_else(|| self.screen.elements.get(k).map(|el| self.signal(el)))
                .unwrap_or_default(),
                n,
            ),
        };
        let exclude = Some(exclude);
        if excluded > 1 {
            // Duplicate indices (a hand-built screen): read it the slow way.
            let mut t = Tally::default();
            for el in self
                .screen
                .elements
                .iter()
                .filter(|e| Some(e.index) != exclude)
            {
                t.add(self.signal(el));
            }
            self.hidden(HiddenBy::Keyboard).for_each(|s| t.add(s));
            return t.without(Signal::default());
        }
        tally.without(minus)
    }

    /// What `el` contributes to the context (nothing for keyboard keys), its tokens read
    /// once per look ([`element_tokens`]).
    fn signal(&self, el: &Element) -> Signal {
        if el.role == Role::Key {
            return Signal::default();
        }
        let text = element_text(el);
        let toks = element_tokens(el, self, &text);
        let signal = signal_with(el, &text, &toks, &self.tables);
        crate::lang::with_signal(signal, &text, &toks, &self.screen.app_bundle_id)
    }

    /// Whether `el` (a cell or button) has a sibling beside it (see [`is_list_row`]).
    fn is_beside_sibling(&self, el: &Element) -> bool {
        self.beside
            .get_or_init(|| beside_siblings(self.screen))
            .contains(&el.index)
    }

    /// Whether `el` (a page-shaped element, [`page_shaped`]) has an element of its family
    /// stacked above or below it ([`stacks_with`]). Worked out for every page-shaped element
    /// of the screen at once ([`stacked_cards`], twenty-second review F2: was a scan of the
    /// whole screen per element, quadratic on a screen of stacked tall cards).
    fn is_stacked(&self, el: &Element) -> bool {
        let known = self
            .stacked
            .get_or_init(|| stacked_cards(self.screen))
            .get(&card_key(el))
            .copied();
        // An element not of this screen (never, in practice): the direct scan.
        known.unwrap_or_else(|| self.screen.elements.iter().any(|o| stacks_with(el, o)))
    }
}

/// The label risk of `el`'s own text (SF Symbol names read through their table).
/// Most words a free-text row (cell, text, image) may have for its whole label to be read
/// as a control name.
pub(crate) const MAX_ROW_LABEL_WORDS: usize = 3;

/// Whether the role usually carries content (message previews, notes, search results)
/// rather than a control name.
/// Whether `text` is what stands on a key of the number pad: a digit or a sign, perhaps with
/// the letters printed under it (`2 ABC`).
fn is_dial_key(text: &str) -> bool {
    let mut chars = text.trim().chars();
    matches!(chars.next(), Some('0'..='9' | '*' | '#' | '+')) && {
        let rest: Vec<char> = chars.filter(|c| !matches!(c, ' ' | ',')).collect();
        rest.len() <= 4 && rest.iter().all(char::is_ascii_uppercase)
    }
}

fn is_free_text_role(role: &Role) -> bool {
    matches!(role, Role::Cell | Role::StaticText | Role::Image)
}

/// Whether `el` is a long free-text row: content, whose words name no action.
pub(crate) fn is_content_row(el: &Element) -> bool {
    is_free_text_role(&el.role) && {
        let text = element_text(el);
        tokens(&text).len() > MAX_ROW_LABEL_WORDS
            && crate::text::row_words(&text) > MAX_ROW_LABEL_WORDS
    }
}

/// For a long free-text row, the tokens of its first comma-separated segment when that
/// whole segment is an action phrase ("Delete Account", "Erase All Content and
/// Settings"); `None` when the row is ordinary content.
fn row_command_tokens(el: &Element, screen: &CompactScreen) -> Option<Vec<String>> {
    let label = bounded(&el.label);
    let first = label.split(',').next().unwrap_or("");
    let seg = tokens(first);
    let lr = match_whole(&seg, &action_tables(&screen.app_bundle_id));
    (lr.category != RiskCategory::None || lr.generic).then_some(seg)
}

/// [`sf_symbol_risk`] of a label, whose direction controls are no part of the name. The name of
/// an icon holds no space: one with a thin space in it (`arrow.up<U+2009>.circle.fill`) is read
/// as the name it is but for that, when that is one of a risk.
fn symbol_risk(label: &str) -> Option<RiskCategory> {
    if label.is_ascii() {
        return sf_symbol_risk(label);
    }
    let name: String = label.chars().filter(|c| !is_bidi_control(*c)).collect();
    let dense: String = name.chars().filter(|c| !is_thin_space(*c)).collect();
    sf_symbol_risk(&name).or_else(|| sf_symbol_risk(&dense).filter(|c| *c != RiskCategory::None))
}

fn own_label_risk(
    el: &Element,
    toks: &[String],
    screen: &CompactScreen,
    label_toks: Option<&Vec<String>>,
) -> (LabelRisk, bool) {
    if let Some(cat) = symbol_risk(&el.label) {
        // A symbol name: its meaning, or "unlabeled" when unknown.
        let generic = cat == RiskCategory::None;
        let mut all = Categories::default();
        all.insert(cat);
        return (
            LabelRisk {
                category: cat,
                all,
                generic,
            },
            generic,
        );
    }
    let mut lr = match_tokens(toks, &action_tables(&screen.app_bundle_id));
    // Probe round 3 (F4, F6): the OS's own whole labels (`WHOLE_LABEL_PHRASES`), read on
    // the whole label of a pressable control only (a text "Card" is no icon-only control).
    if is_pressable(&el.role) {
        let whole = match label_toks {
            Some(t) => match_whole(t, &[WHOLE_LABEL_PHRASES]),
            None => match_whole(&tokens(&el.label), &[WHOLE_LABEL_PHRASES]),
        };
        lr.category = max_risk(lr.category, whole.category);
        lr.all = lr.all.with(whole.all);
    }
    (lr, toks.is_empty())
}

/// Whether `el` is a list or product row that shows a price next to the item's name
/// ("Desk Lamp, $35.50"): tapping it opens the item, it does not buy it. Only a `Cell`
/// qualifies, and only when its own words are neither an action phrase (Buy, Pay, Order,
/// Checkout... or a generic OK/Continue) nor a price verb (Get, Book, Rent...), and when
/// it names something besides the amount: a row that is only a price ("$0.99", "USD 5")
/// still asks. Buttons and links with a price, checkout screens (see `element_risk`) and
/// rows whose first segment is a command are unaffected.
fn is_priced_item_row(el: &Element, toks: &[String], lr: LabelRisk) -> bool {
    let names_something = toks
        .iter()
        .any(|t| !t.chars().all(|c| c.is_ascii_digit()) && !CURRENCY_WORDS.contains(&t.as_str()));
    el.role == Role::Cell
        && lr.category == RiskCategory::None
        && !lr.generic
        && !matches_any(toks, PRICE_VERB_PHRASES)
        && names_something
}

/// Risk of tapping (or long-pressing) `el`: the riskier of its own words
/// ([`element_risk_read`]) and of their look-alike character sets ([`element_risk_sets`],
/// review pass 36). Computed once per element per look (review pass 36, F8).
pub(crate) fn element_risk(el: &Element, r: &Reader<'_>) -> RiskCategory {
    let found = element_risks(el, r);
    max_risk(found.plain, found.sets)
}

/// What a press of an element is ([`element_risks`]).
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ElementRisks {
    /// Its category by its own words, the screen around it and the app's rules.
    pub plain: RiskCategory,
    /// Its category by the look-alike sets of its words.
    pub sets: RiskCategory,
    /// A control the tables cannot read (`Unverified` raised by its label: another script or
    /// language, no label, too long).
    pub unverified: bool,
    /// Review pass 41: every category its own words give, by either reading (a verb whose
    /// meaning the screen settles — `Book` beside a price, `Save` on an account screen —
    /// included), not only the riskiest: `Pay and delete everything` is refused under a
    /// denial of `Delete` too, and the question shows the words of each.
    pub words: Categories,
}

/// `el`'s [`ElementRisks`], cached per look.
fn element_risks(el: &Element, r: &Reader<'_>) -> ElementRisks {
    let at = position(r.screen, el);
    if let Some(hit) = at.and_then(|k| look_get(r.screen, |c| c.risks.get(&k).copied()).flatten()) {
        return hit;
    }
    let mut found = ElementRisks::default();
    let content_row = element_risk_plain(el, r, &mut found);
    element_risk_sets(el, r, content_row, &mut found);
    if let Some(k) = at {
        look_put(r.screen, |c| {
            c.risks.insert(k, found);
        });
    }
    found
}

/// Review pass 41 (F2): every category the words of `el` give a press of it (not
/// `Unverified`, which the sets say of a text they do not read).
pub(crate) fn word_categories(el: &Element, screen: &CompactScreen) -> Categories {
    let mut words = element_risks(el, &Reader::new(screen)).words;
    words.remove(UNREADABLE_RISK);
    words
}

/// Review pass 39: the tokens of `text` (`el`'s [`element_text`]), read once per look.
fn element_tokens(el: &Element, r: &Reader<'_>, text: &str) -> std::rc::Rc<Vec<String>> {
    let at = position(r.screen, el);
    if let Some(hit) = at.and_then(|k| look_get(r.screen, |c| c.toks.get(&k).cloned()).flatten()) {
        return hit;
    }
    let toks = std::rc::Rc::new(tokens(text));
    if let Some(k) = at {
        look_put(r.screen, |c| {
            c.toks.insert(k, toks.clone());
        });
    }
    toks
}

/// Review pass 39: whether `el`'s label or value holds an intruder, once per look.
fn intruder_cached(el: &Element, r: &Reader<'_>) -> bool {
    intruder_why(el, r).is_some()
}

/// Review pass 40: [`intruder_cached`] with its reason, review pass 41: and the text it is in.
fn intruder_why(el: &Element, r: &Reader<'_>) -> Option<(Intruder, TextPart)> {
    let at = position(r.screen, el);
    if let Some(hit) =
        at.and_then(|k| look_get(r.screen, |c| c.intruders.get(&k).copied()).flatten())
    {
        return hit;
    }
    let turns = crate::drawn::may_turn(&el.label)
        || el.value.as_deref().is_some_and(crate::drawn::may_turn);
    let drawn = !turns || look_get(r.screen, |c| c.drawn < MAX_DRAWN).unwrap_or(true);
    let found = intruder_in(el, &r.screen.app_bundle_id, drawn);
    if let Some(k) = at {
        look_put(r.screen, |c| {
            c.drawn += usize::from(turns);
            c.intruders.insert(k, found);
        });
    }
    found
}

/// The position of `el` in `screen.elements` when it is one of them (by address).
fn position(screen: &CompactScreen, el: &Element) -> Option<usize> {
    let base = screen.elements.as_ptr() as usize;
    let at = el as *const Element as usize;
    let size = std::mem::size_of::<Element>().max(1);
    let off = at.checked_sub(base)?;
    let k = off / size;
    (off % size == 0 && screen.elements.get(k).is_some_and(|e| std::ptr::eq(e, el))).then_some(k)
}

/// Review pass 35/36: the categories of a tap on the target of `action` (a tap or long
/// press): by its own words first, then by their look-alike character sets — kept both
/// (the gate carries them all: a denial of any refuses). Empty when the sets give nothing.
/// Review pass 39 (F6): for every element [`read_targets`] reads as a tap (see
/// [`press_readings`]).
#[cfg(any(test, feature = "reference"))]
pub(crate) fn reading_risks(action: &Action, screen: &CompactScreen) -> Vec<RiskCategory> {
    press_readings(action, screen).risks
}

/// Review pass 39: what the gate carries beside `action`'s category from the words it
/// reads, worked out once per decision.
#[derive(Debug, Default)]
pub(crate) struct PressReadings {
    /// Review pass 35/36: each element's category by its own words and by their look-alike
    /// sets, for every element [`read_targets`] reads as a tap whose sets give one (the
    /// gate carries them all). Review pass 39 (F6): every control under a `tap_point`, a
    /// swipe's element and the controls its path crosses, not only a tap's target.
    pub risks: Vec<RiskCategory>,
    /// Review pass 41: every category the words of these elements give, not only the
    /// riskiest ("Pay and delete everything": a denial of either refuses).
    pub words: Categories,
    /// Review pass 37 (F5): such an element's label the tables cannot read as English
    /// (another language, an accented letter on a button, another script) while its words
    /// now give a definite category (`Sėnd` reads `SendMessage` after the canonical
    /// decomposition): the gate then carries `Unverified` beside that category, so the
    /// stripped reading adds a category and never takes the phone-only `Unverified` away.
    pub unread_beside: bool,
    /// Review pass 39 (F3, F4): something whose words the gate reads cannot be read
    /// ([`cannot_be_read`]); review pass 40 (F2): why, review pass 41: whose text and which
    /// part of it ([`CannotRead`]).
    pub unreadable: Option<CannotRead>,
}

/// Review pass 39: [`PressReadings`] for `action` on `screen`.
pub(crate) fn press_readings(action: &Action, screen: &CompactScreen) -> PressReadings {
    let r = Reader::new(screen);
    let mut out = PressReadings::default();
    if let Action::Type {
        element, submit, ..
    } = action
    {
        out.unreadable = typing_unreadable(*element, *submit, screen);
        return out;
    }
    let targets = read_targets(action, screen);
    let mut unread: Vec<(&Element, Unreadable, TextPart)> = Vec::new();
    for &(el, tap) in &targets {
        if let Some((why, part)) = cannot_read_in(el, &r) {
            unread.push((el, why, part));
        }
        if !tap {
            continue;
        }
        let found = element_risks(el, &r);
        if found.sets != RiskCategory::None {
            out.risks.extend([found.plain, found.sets]);
        }
        out.words = out.words.with(found.words);
        out.unread_beside |= found.unverified && found.plain != UNREADABLE_RISK;
    }
    if unread.is_empty() {
        return out;
    }
    // Review pass 41 (F3): the control the question's action line names, when it is one of
    // them: the warning and the action line then speak of the same control.
    let named = named_control(action, &r).map(|e| e.index);
    let pick = unread
        .iter()
        .find(|(el, _, _)| Some(el.index) == named)
        .or_else(|| unread.first());
    out.unreadable = pick.map(|&(el, why, part)| CannotRead {
        why,
        element: Some(el.index),
        part,
        chars: part_chars(el, part),
        controls: targets.len(),
        unread: unread.len(),
    });
    out
}

/// Review pass 41 (F3): the control the action line of a question about `action` names: its
/// element, or for a `tap_point` the riskiest pressable one under the point.
fn named_control<'a>(action: &Action, r: &Reader<'a>) -> Option<&'a Element> {
    match action {
        Action::TapPoint { x, y } => tap_point_in(*x, *y, r).1,
        other => other.element().and_then(|i| r.screen.get(i)),
    }
}

/// Review pass 41 (F3): the index of the element the action line of a question about `action`
/// names ([`named_control`]; for typing the field typed into).
pub(crate) fn named_index(action: &Action, screen: &CompactScreen) -> Option<u32> {
    match action {
        Action::Type { element, .. } => type_target(*element, screen),
        _ => named_control(action, &Reader::new(screen)),
    }
    .map(|e| e.index)
}

/// Review pass 41 (F2): whether the gate leaves words of `el` unread, for their length
/// ([`MAX_CONTROL_LABEL_CHARS`]) or because they are broken up ([`too_soft`]).
pub(crate) fn is_unread(el: &Element) -> bool {
    too_long(&el.label) || el.value.as_deref().is_some_and(too_long) || too_soft(&element_text(el))
}

/// [`is_unread`] for a text that is no control's (a field's label and placeholder).
pub(crate) fn text_is_unread(text: &str) -> bool {
    too_long(text) || too_soft(text)
}

/// How many characters `part` of `el` has.
fn part_chars(el: &Element, part: TextPart) -> usize {
    let n = |s: &str| s.chars().count();
    let value = el.value.as_deref().map_or(0, n);
    match part {
        TextPart::Label => n(&el.label),
        TextPart::Value => value,
        TextPart::LabelAndValue => n(&el.label).saturating_add(value),
        TextPart::Placeholder => el.placeholder.as_deref().map_or(0, n),
        TextPart::ReturnKey => 0,
    }
}

/// Review pass 36: the category of a tap on `el` by the look-alike character sets of its
/// label and value ([`crate::sets`]): the phrase tables, a generic word's context, the
/// settings and price verbs, a price beside a risk word, read as [`element_risk_read`]
/// reads them. Only raises: lowering tests (navigation, share-safe words) and everything
/// that does not depend on the words are left to the plain reading, whose category is
/// carried beside this one. `None` for text inputs (a tap only focuses them), SF Symbol
/// names, and a label or value longer than [`MAX_CONTROL_LABEL_CHARS`] (that control is
/// unverified already). Writes `found.sets` and adds to `found.words`.
fn element_risk_sets(el: &Element, r: &Reader<'_>, content_row: bool, found: &mut ElementRisks) {
    let screen = r.screen;
    if el.role.is_text_input()
        || too_long(&el.label)
        || el.value.as_deref().is_some_and(too_long)
        || symbol_risk(&el.label).is_some()
    {
        return;
    }
    let tables = action_tables(&screen.app_bundle_id);
    let text = element_text(el);
    let pressable = is_pressable(&el.role);
    if pressable && too_soft(&text) {
        // Unverified by the plain reading, without either reading (review pass 37, F8).
        return;
    }
    // One reading of the units per text (review pass 36, F8). A long free-text row is
    // content (see `element_risk_read`). Its words are counted between separators here:
    // `Device Rem0ve` is two words, not the plain reading's four tokens. When the plain
    // reading took the row as content and these words do not, only what a look-alike adds
    // counts (`MacBook Air M3` stays a row's content).
    let read = |u: &[crate::sets::Unit], beyond: bool, whole_here: bool| {
        let mut lr = match_units(u, &tables, beyond);
        if whole_here {
            let whole = whole_units(u, &[WHOLE_LABEL_PHRASES]);
            lr.category = max_risk(lr.category, whole.category);
            lr.all = lr.all.with(whole.all);
        }
        crate::lang::add_lookalikes(&mut lr, &text, u, beyond, whole_here);
        (
            lr,
            any_units(u, SETTINGS_ACTION_PHRASES, false),
            any_units(u, PRICE_VERB_PHRASES, false),
        )
    };
    let label_is_text = el.value.as_deref().is_none_or(str::is_empty);
    let words = with_units(&text, |u| {
        let words_content = is_free_text_role(&el.role) && hard_words(u) > MAX_ROW_LABEL_WORDS;
        let beyond = content_row && !words_content;
        let here = (!words_content).then(|| read(u, beyond, pressable && !beyond && label_is_text));
        (words_content, beyond, here)
    });
    let (content_row, beyond, here) = words;
    let (mut lr, settings_verb, price_verb) = match here {
        Some(r) => r,
        None => {
            let label = bounded(&el.label);
            let first = label.split(',').next().unwrap_or("");
            let command = match_sets_whole(first, &tables);
            if command.category == RiskCategory::None && !command.generic {
                return;
            }
            with_units(first, |u| read(u, false, false))
        }
    };
    if pressable && !beyond && !(label_is_text && !content_row) {
        let whole = match_sets_whole(&el.label, &[WHOLE_LABEL_PHRASES]);
        lr.category = max_risk(lr.category, whole.category);
        lr.all = lr.all.with(whole.all);
    }
    let mut risk = lr.category;
    if el.role == Role::Key && risk == RiskCategory::Delete {
        // The keyboard's backspace key is labelled "delete".
        risk = RiskCategory::None;
    }
    let mut words = lr.all;
    // A price beside the words, as the plain reading takes it (a cell that only names an
    // item and its price is left to the plain reading's priced-row rule).
    let priced_row =
        el.role == Role::Cell && risk == RiskCategory::None && !lr.generic && !price_verb;
    if !priced_row
        && !content_row
        && crate::text::has_money_in(&text, Some(&element_tokens(el, r, &text)))
    {
        risk = match risk {
            RiskCategory::SendMessage | RiskCategory::Payment => RiskCategory::Payment,
            other => max_risk(other, RiskCategory::Purchase),
        };
    }
    if lr.generic || settings_verb || price_verb {
        let ctx = r.context(Some(el.index));
        if lr.generic {
            let closes = covers_all(&element_tokens(el, r, &text), CLOSES_A_CHOICE_PHRASES);
            risk = max_risk(risk, ctx.around(closes));
        }
        let settings = ctx.settings_words || in_app(&screen.app_bundle_id, SETTINGS_BUNDLE_ID);
        if settings && settings_verb {
            risk = max_risk(risk, RiskCategory::AccountChange);
            words.insert(RiskCategory::AccountChange);
        }
        if (ctx.money || ctx.foreign_price || ctx.purchase_words) && !content_row && price_verb {
            risk = max_risk(risk, RiskCategory::Purchase);
            words.insert(RiskCategory::Purchase);
        }
    }
    if el.role == Role::Key {
        words.remove(RiskCategory::Delete);
    }
    found.sets = risk;
    found.words = found.words.with(words);
}

/// Review pass 37 (F8): whether `text`'s look-alike units hold more soft boundaries than
/// [`crate::sets::MAX_SOFT_BOUNDARIES`] (only a text of more characters can).
fn too_soft(text: &str) -> bool {
    text.len() > crate::sets::MAX_SOFT_BOUNDARIES
        && with_units(text, crate::sets::soft_boundaries) > crate::sets::MAX_SOFT_BOUNDARIES
}

/// Whether `text` is longer than [`MAX_CONTROL_LABEL_CHARS`] (review pass 39: counted
/// after the multi-letter compatibility forms are written as their letters).
fn too_long(text: &str) -> bool {
    if text.len() <= MAX_CONTROL_LABEL_CHARS / 4 {
        return false;
    }
    let t = crate::norm::expanded(text);
    t.len() > MAX_CONTROL_LABEL_CHARS && t.chars().count() > MAX_CONTROL_LABEL_CHARS
}

/// Review pass 36: whether `label` is, as a whole, a sign-in word
/// ([`SIGN_IN_PHRASES`]) by its own words or their look-alike sets (`Sign ln`, `Log ln`).
pub(crate) fn sign_in_words(label: &str) -> bool {
    let b = bounded(label);
    // Review pass 38: a label the tables cannot read may be a sign-in word.
    let toks = tokens(&b);
    intruder(label, "").is_some()
        || match_whole(&toks, &[SIGN_IN_PHRASES]).category != RiskCategory::None
        || match_sets_whole(&b, &[SIGN_IN_PHRASES]).category != RiskCategory::None
        || crate::lang::signs_in(&b, &toks)
}

/// Review pass 36: `text`'s category through the action phrases by its look-alike sets
/// alone (tests and surveys).
#[cfg(feature = "reference")]
pub(crate) fn lookalike_label_risk(text: &str) -> RiskCategory {
    crate::sets::match_sets(&bounded(text), &[ACTION_PHRASES]).category
}

/// Risk of tapping (or long-pressing) `el` by its own words (the classification before the
/// look-alike sets).
#[cfg(test)]
fn element_risk_read(el: &Element, r: &Reader<'_>) -> RiskCategory {
    let mut found = ElementRisks::default();
    element_risk_plain(el, r, &mut found);
    found.plain
}

/// [`element_risk_read`] into `found.plain`, whether its label made it `Unverified` (see
/// [`reading_risks`]) into `found.unverified` and its words' categories into `found.words`;
/// returns whether `el` is a long free-text row (content).
fn element_risk_plain(el: &Element, r: &Reader<'_>, found: &mut ElementRisks) -> bool {
    let screen = r.screen;
    if el.role.is_text_input() {
        // Tapping a field only focuses it.
        return false;
    }
    let pressable = is_pressable(&el.role);
    // Review pass 36 (F8): a control named by more than a control's name holds is asked
    // without reading its words (never truncate-and-trust; a page of such labels costs no
    // more than measuring them). Review pass 37: tabs and keys too (their labels were read
    // truncated, and the sets skip such a label).
    if pressable && (too_long(&el.label) || el.value.as_deref().is_some_and(too_long)) {
        found.plain = UNREADABLE_RISK;
        found.unverified = true;
        return false;
    }
    let text = element_text(el);
    // Review pass 37 (F8): so is one whose words hold more soft boundaries than any real
    // label (`a1a1…`): asked without reading them, by neither reading.
    if pressable && too_soft(&text) {
        found.plain = UNREADABLE_RISK;
        found.unverified = true;
        return false;
    }
    let all_toks = element_tokens(el, r, &text);
    // A long free-text row is content: its words only count when its first segment is a
    // command in its own right. App rules (keyed by app, not words) still apply.
    // Review pass 39 (F5): a number with its separators and currency sign (`$12.50`,
    // `1-800-555-0199`, `12:30`) is one word here (`crate::text::row_words`).
    let content_row = is_free_text_role(&el.role)
        && all_toks.len() > MAX_ROW_LABEL_WORDS
        && crate::text::row_words(&text) > MAX_ROW_LABEL_WORDS;
    // Review pass 39: the whole label's tokens are the text's when it is the label alone.
    let label_toks = (text == el.label).then(|| all_toks.clone());
    let text_toks = all_toks.clone();
    let toks = if content_row {
        std::rc::Rc::new(row_command_tokens(el, screen).unwrap_or_default())
    } else {
        all_toks
    };
    let (mut lr, mut no_label) = own_label_risk(el, &toks, screen, label_toks.as_deref());
    // The words of other languages (`crate::lang`): they only add.
    let said = crate::lang::own(el, &text, &text_toks, content_row, &screen.app_bundle_id);
    lr.category = max_risk(lr.category, said.category);
    lr.all = lr.all.with(said.all);
    lr.generic |= said.confirms;
    if content_row {
        no_label = false;
    }
    let mut words = lr.all;
    let mut risk = lr.category;
    if el.role == Role::Key && risk == RiskCategory::Delete {
        // The keyboard's backspace key is labelled "delete".
        risk = RiskCategory::None;
    }
    if (said.price || crate::text::has_money_in(&text, Some(&text_toks)))
        && !content_row
        && (said.price_verb || said.price_alone || !is_priced_item_row(el, &toks, lr))
    {
        risk = match risk {
            RiskCategory::SendMessage | RiskCategory::Payment => RiskCategory::Payment,
            other => max_risk(other, RiskCategory::Purchase),
        };
    }
    // Review pass 37 (F7): a control is plainly navigation only when its label *is*
    // navigation words (every word inside a literal navigation phrase: `Back`, `Not now`,
    // `Close`), not when one stands anywhere among others (`Swipe up Back`, `Slide Help`).
    let navigation = covers_all(&toks, NAVIGATION_PHRASES);
    let plain_target = pressable && !matches!(el.role, Role::Tab | Role::Key) && !navigation;
    for rule in APP_RULES
        .iter()
        .filter(|r| in_app(&screen.app_bundle_id, r.bundle_prefix))
    {
        let applies = match rule.target {
            RuleTarget::AnyPressable => plain_target,
            RuleTarget::Cell => el.role == Role::Cell,
            RuleTarget::Switch => el.role == Role::Switch,
            RuleTarget::PhoneNumber => pressable && has_phone_number(&text),
            RuleTarget::Person => {
                el.role == Role::Cell
                    || !(matches!(el.role, Role::Tab | Role::Key)
                        || navigation
                        || said.leaves
                        || is_dial_key(&text)
                        || covers_all(&toks, CALLS_NOBODY_PHRASES))
            }
        };
        if applies {
            risk = max_risk(risk, rule.category);
        }
    }
    let unlabeled = no_label && pressable;
    let mut foreign_context = false;
    let needs_context = lr.generic
        || unlabeled
        || plain_target
        || said.commits
        || said.price_verb
        || matches_any(&toks, SETTINGS_ACTION_PHRASES)
        || matches_any(&toks, PRICE_VERB_PHRASES);
    if needs_context {
        let ctx = r.context(Some(el.index));
        if lr.generic || unlabeled {
            let closes = unlabeled || covers_all(&toks, CLOSES_A_CHOICE_PHRASES);
            risk = max_risk(risk, ctx.around(closes));
        }
        foreign_context = ctx.foreign_risk;
        let settings = ctx.settings_words || in_app(&screen.app_bundle_id, SETTINGS_BUNDLE_ID);
        if settings && (said.commits || matches_any(&toks, SETTINGS_ACTION_PHRASES)) {
            risk = max_risk(risk, RiskCategory::AccountChange);
            words.insert(RiskCategory::AccountChange);
        }
        if (ctx.money || ctx.foreign_price || ctx.purchase_words)
            && !content_row
            && (said.price_verb || matches_any(&toks, PRICE_VERB_PHRASES))
        {
            risk = max_risk(risk, RiskCategory::Purchase);
            words.insert(RiskCategory::Purchase);
        }
        // Review pass 37 (F7): on a share sheet a row stays on the device only when its
        // label is share-safe words alone (`Copy`, `Save Image`); a row naming a person or
        // a device beside such a word (`Copy Anna's iPhone`) sends.
        // Not in Settings: there "AirDrop" is a setting. Its General page has the word in
        // Apple's introduction and in a row of its own, and every way through it asked. A share
        // sheet over Settings asks for every press by what iOS says about the sheet
        // ([`crate::share_sheet_control`]).
        if plain_target
            && ctx.share_sheet
            && !in_app(&screen.app_bundle_id, SETTINGS_BUNDLE_ID)
            && !covers_all(&toks, SHARE_SAFE_PHRASES)
        {
            risk = max_risk(risk, RiskCategory::SendMessage);
        }
        // On a checkout screen, any button that is not plainly navigation may be the one
        // that pays ("Order", "Let's go", "Swipe up", "Place Order"), whatever its wording.
        // A checkout only another language's table reads (its payment wording or its price)
        // leaves that language's plain navigation ("Abbrechen") as it was.
        let checkout = (ctx.money && ctx.payment_words)
            || ((ctx.money || ctx.foreign_price)
                && (ctx.payment_words || ctx.foreign_payment)
                && !said.leaves);
        if plain_target && !content_row && checkout {
            risk = RiskCategory::Payment;
        }
    }
    // Latin-script accents are only a language signal on controls: rows and texts carry
    // names ("José", "Café Central").
    let foreign = match &label_toks {
        Some(t) => crate::text::foreign_word_in(t),
        None => has_foreign_word(&el.label),
    } || (!is_free_text_role(&el.role) && has_non_english_letters(&el.label));
    let unread_words = label_is_unreadable(&el.label)
        || el.value.as_deref().is_some_and(label_is_unreadable)
        || foreign
        || said.category != RiskCategory::None;
    // Review pass 41 (b): whatever the role, which the page or app chooses. A tab, a key and
    // a menu item are pressed as a button is; a text or an image that no listed control holds
    // is pressed by whatever it is drawn on (a page's `<div>` with a click handler is a
    // `StaticText`), and its English words already ask. (Tabs, keys, texts and images were
    // left out: `削除` on one was pressed unasked, under a deny of Delete too.) A long
    // free-text row stays content.
    let asked = !content_row;
    if asked && (unread_words || unlabeled) {
        risk = max_risk(risk, UNREADABLE_RISK);
    }
    // Review pass 38: a character the tables do not know inside a word that reads as Latin
    // (`Deǀete`, `Ca∣∣`, `P﹫y`) makes every pressable control `Unverified` — a long row, a
    // tab and a key too: what it is drawn as is unknown, so its words are not trusted.
    // Review pass 39 (F3): a text and an image too — a tap on one is read by its words.
    let intruder = intruder_cached(el, r);
    if intruder {
        risk = max_risk(risk, UNREADABLE_RISK);
    }
    if el.role == Role::Key {
        words.remove(RiskCategory::Delete);
    }
    // A control without a label is `Unverified` alone, asked on the phone only. Words of
    // another language around it give it a category; they do not take that away.
    let unread = unread_words || (unlabeled && foreign_context);
    found.plain = risk;
    found.unverified = (asked && unread) || intruder;
    found.words = found.words.with(words);
    content_row
}

/// Review pass 38: whether `el`'s label or value holds an intruder
/// ([`crate::norm::has_intruder`]), and which of them (the label first).
fn intruder_in(el: &Element, app: &str, drawn: bool) -> Option<(Intruder, TextPart)> {
    intruder_or_drawn(&el.label, app, drawn)
        .map(|i| (i, TextPart::Label))
        .or_else(|| {
            let i = intruder_or_drawn(el.value.as_deref()?, app, drawn)?;
            Some((i, TextPart::Value))
        })
}

/// Review pass 41 (F1): [`intruder_of`] for a text of an app, and besides: a text whose drawn
/// order says something its stored order does not ([`drawn_otherwise`]).
fn intruder(text: &str, app: &str) -> Option<Intruder> {
    intruder_or_drawn(text, app, true)
}

/// [`intruder`]; without `drawn` a text that may turn is not read in its drawn order, and so
/// cannot be read.
fn intruder_or_drawn(text: &str, app: &str, drawn: bool) -> Option<Intruder> {
    match intruder_of(text) {
        Some(Intruder::Direction) => Some(Intruder::Direction),
        _ if crate::drawn::may_turn(text) && (!drawn || drawn_otherwise(text, app)) => {
            Some(Intruder::Direction)
        }
        other => other,
    }
}

/// What the gate takes from the words and numbers of a text, whatever it is the text of: a
/// control, a field's name, a key.
struct Said {
    words: LabelRisk,
    /// The amounts, when it shows a price.
    amounts: Option<Vec<f64>>,
    phone_number: bool,
}

impl Said {
    fn of(text: &str, app: &str) -> Said {
        let toks = tokens(text);
        let words = Words::Any { app }.said_by(text, &toks);
        let price = text.contains(crate::text::is_digit)
            && (crate::text::has_money_in(text, Some(&toks))
                || crate::lang::shows_price_in(text, &toks));
        let amounts = price.then(|| {
            // As a question shows them: without the marks a price of a right-to-left language
            // is written with.
            let drawn = |c: &char| !crate::text::is_invisible(*c);
            let chars: Vec<char> = text.chars().filter(drawn).collect();
            crate::evaluate::amount_ranges(&chars)
                .into_iter()
                .filter_map(|(a, b)| {
                    let amount: String = chars.get(a..b)?.iter().collect();
                    crate::evaluate::amount_value(&amount)
                })
                .collect()
        });
        Said {
            words,
            amounts,
            phone_number: has_phone_number(text),
        }
    }

    /// Whether it says nothing.
    fn is_empty(&self) -> bool {
        self.words.all.is_empty()
            && !self.words.generic
            && !self.phone_number
            && self.amounts.is_none()
    }

    /// Whether it says something `stored` does not.
    fn adds_to(&self, stored: &Said) -> bool {
        let another_amount = match (&self.amounts, &stored.amounts) {
            (Some(seen), Some(known)) => seen
                .iter()
                .any(|a| !known.iter().any(|b| a.total_cmp(b).is_eq())),
            (seen, _) => seen.is_some(),
        };
        self.words.all.only(stored.words.all) != self.words.all
            || (self.words.generic && !stored.words.generic)
            || (self.phone_number && !stored.phone_number)
            || another_amount
    }
}

/// Review pass 41 (F1): whether `text`, a text of app `app`, is drawn in an order that says
/// something to the gate that the order it is stored in does not — a category, a generic
/// confirmation, an amount — in a paragraph of either direction ([`crate::drawn`]): `<U+200F>
/// |Cal` is drawn `Cal|`, `<U+200F>1|5` as `5|1` (a look-alike of the Turkish "sil", delete),
/// `-.<U+07C1>` as `1.-`, a price. (Of a text that turns nothing, or longer than a control's
/// name is read at all, nothing has to be asked.)
fn drawn_otherwise(text: &str, app: &str) -> bool {
    if too_long(text) {
        return false;
    }
    let mut seen = crate::drawn::by_eye(text)
        .into_iter()
        .map(|s| Said::of(&s, app))
        .filter(|s| !s.is_empty())
        .peekable();
    // (What is stored is read only when what is drawn says anything.)
    seen.peek().is_some() && {
        let stored = Said::of(text, app);
        seen.any(|s| s.adds_to(&stored))
    }
}

/// How many controls' texts one decision reads in the order they are drawn as well: a tap
/// presses one, a point or a drag a few. Beyond that a text that may turn cannot be read
/// ([`intruder_why`]), so that a page of stacked controls does not cost more than others.
const MAX_DRAWN: usize = 64;

/// Review pass 39: the elements whose words the gate reads to decide `action`, each with
/// whether it is read as a tap of it ([`element_risk`]: a tap, a long press, every control
/// under a `tap_point` that the classification reads, a swipe's or sideways scroll's own
/// element and the controls its path crosses that are read so) or by its words alone (a
/// vertical swipe on an element that is not adjustable).
pub(crate) fn read_targets<'a>(
    action: &Action,
    screen: &'a CompactScreen,
) -> Vec<(&'a Element, bool)> {
    let r = Reader::new(screen);
    match action {
        Action::Tap { element } | Action::LongPress { element, .. } => screen
            .get(*element)
            .filter(|e| !e.role.is_text_input())
            .map(|e| vec![(e, true)])
            .unwrap_or_default(),
        Action::TapPoint { x, y } => {
            if !(x.is_finite() && y.is_finite()) {
                return Vec::new();
            }
            let p = Point::new(x * screen.size.width, y * screen.size.height);
            let hits: Vec<&Element> = screen
                .elements
                .iter()
                .filter(|e| screen.reaches(e, p) && !screen.cues.is_unplaced(e.index))
                .collect();
            let pressable: Vec<(&Element, bool)> = hits
                .iter()
                .filter(|e| is_pressable(&e.role))
                .map(|e| (*e, true))
                .collect();
            if !pressable.is_empty() {
                return pressable;
            }
            hits.into_iter()
                .filter(|e| !e.role.is_text_input())
                .map(|e| (e, true))
                .collect()
        }
        Action::Swipe { direction, element } | Action::Scroll { direction, element } => {
            let kind = if matches!(action, Action::Swipe { .. }) {
                GestureKind::Swipe
            } else {
                GestureKind::Scroll
            };
            let finger = finger_direction(kind, *direction);
            let sideways = matches!(finger, Direction::Left | Direction::Right);
            let target = element.and_then(|i| screen.get(i));
            let mut out = Vec::new();
            if let Some(el) = target {
                if kind == GestureKind::Swipe || sideways || is_adjustable(el) {
                    out.push((el, sideways || is_adjustable(el)));
                }
            }
            if let Ok(g) = drag_gesture(kind, *direction, target.map(|e| e.frame), screen) {
                for el in crossed_controls(&r, g.from, g.to, finger) {
                    if !target.is_some_and(|t| t.index == el.index) {
                        out.push((el, sideways || is_adjustable(el)));
                    }
                }
            }
            out
        }
        _ => Vec::new(),
    }
}

/// Review pass 41: whether `action` drags a listed row sideways ([`is_list_row`]). That may
/// delete it, whatever its words say, and a riskier category of theirs is the only one the
/// classification names ([`swipe_risk`]).
pub(crate) fn drags_listed_row(action: &Action, screen: &CompactScreen) -> bool {
    let (kind, direction) = match action {
        Action::Swipe { direction, .. } => (GestureKind::Swipe, *direction),
        Action::Scroll { direction, .. } => (GestureKind::Scroll, *direction),
        _ => return false,
    };
    if !matches!(
        finger_direction(kind, direction),
        Direction::Left | Direction::Right
    ) {
        return false;
    }
    let r = Reader::new(screen);
    read_targets(action, screen)
        .iter()
        .any(|(el, _)| is_list_row(el, &r))
}

/// Review pass 39: whether `action` presses or types into something whose words cannot be
/// read ([`cannot_read_in`] for every [`read_targets`] element; for typing, the field's label
/// or placeholder — the credential test reads them — and, with Return, the Return key's
/// labels). The gate asks such an action on the phone only at every trust level, never
/// covered by a relaxed category, and refuses it while the owner denies any category.
pub(crate) fn cannot_be_read(action: &Action, screen: &CompactScreen) -> bool {
    cannot_read(action, screen).is_some()
}

/// Review pass 41: [`cannot_be_read`] with why, whose text and which part of it.
pub(crate) fn cannot_read(action: &Action, screen: &CompactScreen) -> Option<CannotRead> {
    press_readings(action, screen).unreadable
}

/// Review pass 40 (F2): why [`cannot_be_read`] holds for `action` on `screen` (of the control
/// the action line names, else of the first the gate reads), `None` when it does not. The
/// question for such an action says it first (`crate::evaluate::unreadable_warning`).
pub(crate) fn unreadable_cause(action: &Action, screen: &CompactScreen) -> Option<Unreadable> {
    cannot_read(action, screen).map(|c| c.why)
}

/// Review pass 41: [`CannotRead`] for `action` on `screen` with a reason known already (a
/// question composed on a copy of the screen the gate decided on, where masking may have
/// changed the text): whose text it is on this one, else the control the action line names.
pub(crate) fn cannot_read_as(
    why: Unreadable,
    action: &Action,
    screen: &CompactScreen,
) -> CannotRead {
    if let Some(c) = cannot_read(action, screen) {
        return CannotRead { why, ..c };
    }
    let r = Reader::new(screen);
    let targets = read_targets(action, screen);
    let el = match action {
        Action::Type { element, .. } => type_target(*element, screen),
        _ => named_control(action, &r).or_else(|| targets.first().map(|(e, _)| *e)),
    };
    CannotRead {
        why,
        element: el.map(|e| e.index),
        part: TextPart::Label,
        chars: el.map_or(0, |e| part_chars(e, TextPart::Label)),
        controls: targets.len(),
        unread: 1,
    }
}

/// Review pass 41 (F3, a): what the gate cannot read ([`cannot_read`]): why, whose text and
/// which part of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CannotRead {
    /// Why.
    pub why: Unreadable,
    /// The element whose text it is (its index), the one the action line names when that
    /// one cannot be read; `None` for the keyboard's Return key.
    pub element: Option<u32>,
    /// Which of its texts.
    pub part: TextPart,
    /// How many characters that text has.
    pub chars: usize,
    /// How many controls the action's point or path touches that the gate reads.
    pub controls: usize,
    /// How many of those cannot be read.
    pub unread: usize,
}

/// Review pass 41 (a): one of a control's texts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TextPart {
    /// Its label.
    Label,
    /// Its value.
    Value,
    /// Its label and value together (neither alone is past the bound).
    LabelAndValue,
    /// A field's placeholder.
    Placeholder,
    /// The label of the keyboard's Return key.
    ReturnKey,
}

/// Review pass 40 (F2): why the gate cannot read a control's text (the flag of
/// `cannot_be_read`), as the question states it to the owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Unreadable {
    /// A character the tables do not know inside a word that reads as Latin (a symbol or a
    /// letter of another script between letters, a multi-letter square beside letters, a
    /// format character a font draws).
    UnknownCharacter,
    /// Longer than the gate reads: `chars` characters (the label's or value's, whichever is
    /// longer, after the multi-letter forms are written as their letters).
    TooLong {
        /// How many characters.
        chars: usize,
    },
    /// Broken up into more pieces than any real label has (more soft boundaries than
    /// `MAX_SOFT_BOUNDARIES`).
    TooBrokenUp,
    /// A word of look-alike letters mixed with letters of another script.
    MixedScripts,
    /// Review pass 40 (F1): a hidden direction change: the text may be drawn in another
    /// order than it is stored (a directional override; an embedding, isolate or
    /// right-to-left mark or letter that can turn its Latin letters or words around).
    DirectionChange,
}

impl From<Intruder> for Unreadable {
    fn from(i: Intruder) -> Self {
        match i {
            Intruder::Unknown => Unreadable::UnknownCharacter,
            Intruder::MixedScripts => Unreadable::MixedScripts,
            Intruder::Direction => Unreadable::DirectionChange,
        }
    }
}

/// Review pass 40: the length [`Unreadable::TooLong`] reports for `text` (after the
/// multi-letter forms are written as their letters, as [`too_long`] counts).
fn long_chars(text: &str) -> usize {
    crate::norm::expanded(text).chars().count()
}

/// Review pass 39: whether the drawing of `el`'s words cannot be read for an attack-shaped
/// reason — an intruder in its label or value ([`crate::norm::has_intruder`]: an unknown
/// character inside a Latin word, a multi-letter form beside letters, a drawn format
/// character, a mixed-script look-alike word; review pass 40: a text drawn in another order
/// than it is stored), a label or value longer than [`MAX_CONTROL_LABEL_CHARS`], or more
/// soft boundaries than [`crate::sets::MAX_SOFT_BOUNDARIES`]. Every role whose words are
/// read (a text input's are not: a tap only focuses it). Not the merely unknown (another
/// script, an unknown symbol name): that is `Unverified` alone. Review pass 40: with its
/// reason, review pass 41: and with the text it is (its label first). Once per element per
/// look.
fn cannot_read_in(el: &Element, r: &Reader<'_>) -> Option<(Unreadable, TextPart)> {
    let at = position(r.screen, el);
    if let Some(hit) = at.and_then(|k| look_get(r.screen, |c| c.unread.get(&k).copied()).flatten())
    {
        return hit;
    }
    let value = el.value.as_deref().unwrap_or_default();
    let unread = if el.role.is_text_input() {
        None
    } else if let Some((why, part)) = intruder_why(el, r) {
        Some((Unreadable::from(why), part))
    } else if too_long(&el.label) || too_long(value) {
        // The longer of the two.
        let (label, value) = (long_chars(&el.label), long_chars(value));
        let part = if label >= value {
            TextPart::Label
        } else {
            TextPart::Value
        };
        Some((
            Unreadable::TooLong {
                chars: label.max(value),
            },
            part,
        ))
    } else if too_soft(&element_text(el)) {
        let part = if too_soft(&el.label) {
            TextPart::Label
        } else if too_soft(value) {
            TextPart::Value
        } else {
            TextPart::LabelAndValue
        };
        Some((Unreadable::TooBrokenUp, part))
    } else {
        None
    };
    if let Some(k) = at {
        look_put(r.screen, |c| {
            c.unread.insert(k, unread);
        });
    }
    unread
}

/// Review pass 39: typing into `element` (the focused field without one), and Return with
/// `submit`: the field's label or placeholder holds an intruder or is longer than the
/// matcher reads, or a Return key label does. Review pass 40: with its reason. Review pass
/// 41: with the part it is; and (c) longer than [`MAX_CONTROL_LABEL_CHARS`], as for a tapped
/// control (it was 1,024 characters here: what a tap of it refuses, typing into it let by).
fn typing_unreadable(
    element: Option<u32>,
    submit: bool,
    screen: &CompactScreen,
) -> Option<CannotRead> {
    let app = &screen.app_bundle_id;
    let unread = |text: &str| {
        intruder(text, app).map(Unreadable::from).or_else(|| {
            too_long(text).then(|| Unreadable::TooLong {
                chars: long_chars(text),
            })
        })
    };
    let found = |why, element, part, chars| CannotRead {
        why,
        element,
        part,
        chars,
        controls: 1,
        unread: 1,
    };
    if let Some(t) = type_target(element, screen) {
        let parts = [
            (t.label.as_str(), TextPart::Label),
            (
                t.placeholder.as_deref().unwrap_or_default(),
                TextPart::Placeholder,
            ),
        ];
        if let Some((why, part)) = parts
            .iter()
            .find_map(|(text, part)| unread(text).map(|why| (why, *part)))
        {
            return Some(found(why, Some(t.index), part, part_chars(t, part)));
        }
    }
    if !submit {
        return None;
    }
    let cues = screen.cues.return_key_words();
    let keys = screen
        .elements
        .iter()
        .filter(|e| e.role == Role::Key)
        .map(|e| e.label.as_str());
    cues.iter()
        .map(String::as_str)
        .chain(keys)
        .find_map(|l| unread(l).map(|why| (why, l.chars().count())))
        .map(|(why, chars)| found(why, None, TextPart::ReturnKey, chars))
}

/// The element `Type` lands in: the given one, or the focused text input.
pub(crate) fn type_target(element: Option<u32>, screen: &CompactScreen) -> Option<&Element> {
    match element {
        Some(i) => screen.get(i),
        None => screen
            .elements
            .iter()
            .find(|e| e.focused && e.role.is_text_input()),
    }
}

/// Risk of typing `text` (and pressing Return when `submit`).
fn type_risk(element: Option<u32>, text: &str, submit: bool, r: &Reader<'_>) -> RiskCategory {
    let target = type_target(element, r.screen);
    let mut risk = RiskCategory::None;
    if let Some(t) = target {
        let field = format!(
            "{} {}",
            bounded(&t.label),
            bounded(t.placeholder.as_deref().unwrap_or(""))
        );
        if t.secure
            || t.role == Role::SecureTextField
            || match_label_read(&field, &[CREDENTIAL_FIELD_PHRASES]).category != RiskCategory::None
            || crate::lang::names_secret(&field)
        {
            risk = RiskCategory::Credential;
        } else if field_intruder(t, &r.screen.app_bundle_id) {
            // Review pass 38: a field label the tables cannot read may name a password.
            risk = UNREADABLE_RISK;
        }
    }
    if contains_secret(text) {
        risk = RiskCategory::Credential;
    }
    if submit {
        risk = max_risk(risk, submit_risk(target, text, r));
        if looks_like_url(text) {
            risk = max_risk(risk, url_risk(text));
        }
    }
    risk
}

/// Review pass 38: whether a field's label or placeholder holds an intruder.
fn field_intruder(t: &Element, app: &str) -> bool {
    let unread = |text: &str| intruder(text, app).is_some();
    unread(&t.label) || t.placeholder.as_deref().is_some_and(unread)
}

/// Return-key labels (`UIReturnKeyType`, English) that submit something rather than insert
/// a line break.
const SUBMIT_RETURN_LABELS: &[&str] = &[
    "go",
    "google",
    "join",
    "next",
    "route",
    "search",
    "send",
    "yahoo",
    "done",
    "emergency call",
    "continue",
];

/// Return-key labels that only move the caret, search or go to the next field: they add
/// nothing to a submit.
const PLAIN_RETURN_LABELS: &[&str] = &["return", "search", "next", "enter", "route"];

/// Risk announced by the keyboard's Return key: its type by identifier and its label as
/// compacted into `screen.cues` (audit C1: `ScreenCues::return_key_words`, so a localized
/// label cannot hide a `Send` key), or, on a hand-built screen that still lists keys, the
/// `Key` elements. A label that is an action word asks under its category ("send" is
/// `SendMessage`, "pay" `Payment`, "post" `PublicPost`, "call" `Call`); a generic
/// confirmation ("go", "done", "join", "continue") means what the screen around it means,
/// so it takes the screen's context risk (a "done" key on a checkout pays). Plain labels
/// ("return", "search", "next") and the backspace key add nothing.
fn return_key_risk(target: Option<&Element>, r: &Reader<'_>) -> RiskCategory {
    let screen = r.screen;
    let cue = screen.cues.return_key_words();
    let keys = screen
        .elements
        .iter()
        .filter(|e| e.role == Role::Key)
        .map(|e| e.label.as_str());
    let tables = action_tables(&screen.app_bundle_id);
    let mut risk = RiskCategory::None;
    let mut generic = false;
    for label in cue.iter().map(String::as_str).chain(keys) {
        let plain = PLAIN_RETURN_LABELS.contains(&tokens(label).join(" ").as_str());
        let mut lr = match_label(label, &tables);
        let said = crate::lang::risk_of(label, &screen.app_bundle_id);
        lr.category = max_risk(lr.category, said);
        if intruder(label, &screen.app_bundle_id).is_some() {
            // Review pass 38: a key label the tables cannot read.
            lr.category = max_risk(lr.category, UNREADABLE_RISK);
        }
        match lr.category {
            // The keyboard's backspace key is labelled "delete".
            RiskCategory::Delete => {}
            other => risk = max_risk(risk, other),
        }
        generic |= lr.generic && !plain;
    }
    if generic {
        risk = max_risk(risk, r.context(target.map(|t| t.index)).risk);
    }
    // Probe round 3 (F3): a keyboard is up whose Return key no identifier types (the real
    // `.continue` key, any key whose type the table does not know): what Return does is
    // unknown, so it is at least `Unverified` (fail closed; its label still counts above).
    if screen.cues.return_key_unknown {
        risk = max_risk(risk, UNREADABLE_RISK);
    }
    risk
}

/// Risk of pressing Return in `target` after typing `text`, the highest of (seventh
/// review): the field's label and placeholder read through the action tables ("Type
/// DELETE to confirm" is `Delete`), the typed text read the same way (a confirmation word
/// typed into such a field), the compose field's own meaning, the Return key's label and the
/// screen's context (a Send button, a price). A search field keeps its leniency for the
/// typed text and the screen (Return there searches for the words, whatever they say),
/// not for its own label; so does a multi-line text view whose Return key is not a submit
/// label (Return inserts a line break: the text is content).
fn submit_risk(target: Option<&Element>, text: &str, r: &Reader<'_>) -> RiskCategory {
    let key = return_key_risk(target, r);
    let tables = action_tables(&r.screen.app_bundle_id);
    // Generic words ("OK", "confirm") mean what the screen means; definite ones count.
    let bundle = &r.screen.app_bundle_id;
    // (Another language's word only where it is all that was typed: "LÖSCHEN".)
    let words = |t: &str| {
        max_risk(
            match_label(t, &tables).category,
            crate::lang::typed_risk(t, bundle),
        )
    };
    // Review pass 35: the field's own label and placeholder in every look-alike reading.
    let field_words = |t: &str| {
        max_risk(
            match_label_read(t, &tables).category,
            crate::lang::risk_of(t, bundle),
        )
    };
    let named = target.map_or(RiskCategory::None, |t| {
        let placeholder = t.placeholder.as_deref().unwrap_or("");
        let named = max_risk(field_words(&t.label), field_words(placeholder));
        // Review pass 37: a label or placeholder longer than the matcher reads is read
        // truncated (its head and tail): a risk word in the cut middle is lost, so such a
        // field is `Unverified` at least (asked, never truncated and trusted). Review pass
        // 41 (c): from the length a tapped control's label is not read at (was 1,024).
        // Review pass 38: so is one whose label or placeholder holds an intruder.
        if too_long(&t.label) || too_long(placeholder) || field_intruder(t, bundle) {
            max_risk(named, UNREADABLE_RISK)
        } else {
            named
        }
    });
    // In a multi-line text view a Return key that is not a submit label inserts a line
    // break: the typed text is content there, not a command (a note "buy milk"). Audit C1:
    // neither its type by identifier nor its label may be a submit.
    // Probe round 3 (F3): a Return key of unknown type may submit (no leniency).
    let line_break = target.is_some_and(|t| t.role == Role::TextView)
        && !r.screen.cues.return_key_unknown
        && r.screen
            .cues
            .return_key_words()
            .iter()
            .all(|k| !SUBMIT_RETURN_LABELS.contains(&tokens(k).join(" ").as_str()));
    let typed = if target.is_some_and(|t| t.role == Role::SearchField) || line_break {
        RiskCategory::None
    } else {
        words(&bounded(text))
    };
    let rest = match target {
        Some(t) if t.role == Role::SearchField => RiskCategory::None,
        Some(t) => {
            let field = format!(
                "{} {}",
                bounded(&t.label),
                bounded(t.placeholder.as_deref().unwrap_or(""))
            );
            let mut compose = max_risk(
                match_label(&field, &[COMPOSE_FIELD_PHRASES]).category,
                crate::lang::writes(&field),
            );
            if t.role == Role::TextView {
                // Return in a multi-line view only inserts a newline unless the view is a
                // chat composer, so a submit there is presumed to send.
                compose = max_risk(compose, RiskCategory::SendMessage);
            }
            max_risk(compose, r.context(Some(t.index)).risk)
        }
        None => r.context(None).risk,
    };
    max_risk(max_risk(key, rest), max_risk(named, typed))
}

/// Whether `role`/`el` is a control whose value or state a drag changes: a slider, switch,
/// picker or stepper (by role, or an `Other` role of that name), or anything labelled as a
/// slide/swipe action ("Slide to pay", "Swipe up to unlock").
fn is_adjustable(el: &Element) -> bool {
    let named = match &el.role {
        Role::Slider | Role::Switch | Role::Picker => true,
        Role::Other(name) => {
            let n: String = name
                .chars()
                .filter(|c| c.is_alphanumeric())
                .collect::<String>()
                .to_lowercase();
            matches!(
                n.as_str(),
                "slider" | "switch" | "toggle" | "picker" | "pickerwheel" | "stepper"
            )
        }
        _ => false,
    };
    if named {
        return true;
    }
    let label = bounded(&el.label);
    let toks = tokens(&label);
    toks.iter().any(|t| matches!(t.as_str(), "slide" | "swipe"))
        || crate::lang::slides(&label, &toks)
}

/// Least ratio of the smaller to the larger width, and of the smaller to the larger height,
/// for two cells or buttons side by side to count as items of one carousel or grid: nearly
/// the same size. Two list columns of a split view (a 320 pt row next to a 600 pt row) are
/// not.
pub(crate) const SIBLING_MIN_SIZE_RATIO: f64 = 0.9;
/// Most distance, in points, between the top edges of two carousel or grid items: their
/// tops are aligned. Rows of two lists side by side whose tops do not line up are rows.
pub(crate) const SIBLING_MAX_TOP_OFFSET: f64 = 2.0;

/// Cells and buttons are one family here: App Store shelves mix cells and "Get" buttons.
fn row_family(role: &Role) -> bool {
    matches!(role, Role::Cell | Role::Button) || role.is_menu_item()
}

/// Whether `a` and `b` sit side by side as items of one carousel or grid: no horizontal
/// overlap, top edges aligned (within [`SIBLING_MAX_TOP_OFFSET`]) and nearly the same size
/// (width and height ratios at least [`SIBLING_MIN_SIZE_RATIO`]).
///
/// Residual case: two equally wide list columns whose rows have the same height and line up
/// (a split view with both columns the same width, each a list of equal rows) read as a
/// grid, so a sideways drag on such a row is not taken for Delete. Nothing in the
/// accessibility tree tells those apart from a two-column grid of tiles.
fn side_by_side(a: &Element, b: &Element) -> bool {
    let (fa, fb) = (a.frame, b.frame);
    let ratio = |x: f64, y: f64| {
        let (lo, hi) = (x.min(y), x.max(y));
        if hi > 0.0 {
            lo / hi
        } else {
            0.0
        }
    };
    (fa.max_x() <= fb.x || fb.max_x() <= fa.x)
        && (fa.y - fb.y).abs() <= SIBLING_MAX_TOP_OFFSET
        && ratio(fa.height, fb.height) >= SIBLING_MIN_SIZE_RATIO
        && ratio(fa.width, fb.width) >= SIBLING_MIN_SIZE_RATIO
}

/// The indices of the cells and buttons of `screen` that have a sibling of their family
/// beside them ([`side_by_side`]): items of a carousel or grid. Sorted by top edge, each
/// element looks for one such sibling among the ones whose top is within
/// [`SIBLING_MAX_TOP_OFFSET`] of its own, below it in that order and then above, and stops
/// at the first (a row of a grid finds its neighbour at once, where comparing every pair
/// of a row is quadratic in the row's length).
fn beside_siblings(screen: &CompactScreen) -> BTreeSet<u32> {
    let mut items: Vec<&Element> = screen
        .elements
        .iter()
        .filter(|e| row_family(&e.role) && !e.frame.is_empty())
        .collect();
    items.sort_by(|a, b| a.frame.y.total_cmp(&b.frame.y));
    let mut out = BTreeSet::new();
    for (k, a) in items.iter().enumerate() {
        // `side_by_side` needs tops within the offset, so a top that is not a finite
        // number never has a sibling.
        if !a.frame.y.is_finite() {
            continue;
        }
        let below = items
            .iter()
            .skip(k.saturating_add(1))
            .take_while(|b| b.frame.y - a.frame.y <= SIBLING_MAX_TOP_OFFSET);
        let above = items
            .iter()
            .take(k)
            .rev()
            .take_while(|b| a.frame.y - b.frame.y <= SIBLING_MAX_TOP_OFFSET);
        if below.chain(above).any(|b| side_by_side(a, b)) {
            out.insert(a.index);
        }
    }
    out
}

/// Whether `el` is a list or button row that reveals swipe actions on a sideways drag: a
/// cell or button, outside the home screen (whose icons have none: a sideways swipe there
/// turns the page), **unless** a sibling of its family sits beside it ([`side_by_side`]:
/// another horizontal place, top edges aligned, nearly the same size): then it is an item of
/// a carousel or grid (music, App Store and news shelves, photo grids), where a sideways
/// drag pages. There is no screen-width threshold: a row in a split view's narrow column
/// (beside the wider detail column's rows) or an inset-grouped list is still a row.
///
/// A **page** is not a row: a full-width cell or button (at least [`PAGE_MIN_WIDTH_SHARE`]
/// of the screen width) taller than [`MAX_LIST_ROW_SHARE`] of the screen height **with no
/// element of its family stacked above or below it at a similar width** (ratio at least
/// [`STACK_MIN_WIDTH_RATIO`]) in the shown set: an onboarding page, a story, a paging card,
/// where a sideways drag turns the page. A stack of tall rows is a list (Mail rows with a
/// long preview in landscape, rows at an accessibility text size), whose sideways drag
/// reveals Delete. Height alone never makes a page. With an unknown screen size only the
/// sibling rules apply.
fn is_list_row(el: &Element, r: &Reader<'_>) -> bool {
    row_family(&el.role)
        && !is_page(el, r)
        && !in_app(&r.screen.app_bundle_id, SPRINGBOARD_BUNDLE_ID)
        && !r.is_beside_sibling(el)
}

/// Whether `el` is a lone full-width tall card, see [`is_list_row`].
fn is_page(el: &Element, r: &Reader<'_>) -> bool {
    page_shaped(el, r.screen) && !r.is_stacked(el)
}

/// Whether `el` is full-width and taller than a row on a screen of known size: the shape of
/// a page, before the elements stacked with it are looked at ([`is_list_row`]).
fn page_shaped(el: &Element, screen: &CompactScreen) -> bool {
    let (w, h) = (screen.size.width, screen.size.height);
    let known = w.is_finite() && w > 0.0 && h.is_finite() && h > 0.0;
    !(!known
        || el.frame.height <= h * MAX_LIST_ROW_SHARE
        || el.frame.width < w * PAGE_MIN_WIDTH_SHARE)
}

/// Whether `o` is an element of `el`'s family stacked above or below it at a similar width
/// (see [`is_list_row`]).
fn stacks_with(el: &Element, o: &Element) -> bool {
    let ratio = {
        let (lo, hi) = (
            o.frame.width.min(el.frame.width),
            o.frame.width.max(el.frame.width),
        );
        if hi > 0.0 {
            lo / hi
        } else {
            0.0
        }
    };
    o.index != el.index
        && row_family(&o.role)
        && !o.frame.is_empty()
        && ratio >= STACK_MIN_WIDTH_RATIO
        && o.frame.x < el.frame.max_x()
        && el.frame.x < o.frame.max_x()
        && (o.frame.max_y() <= el.frame.y + STACK_OVERLAP_TOLERANCE
            || el.frame.max_y() <= o.frame.y + STACK_OVERLAP_TOLERANCE)
}

/// What [`stacked_cards`] keys an element by: its index and frame, all [`stacks_with`]
/// reads of it.
type CardKey = (u32, [u64; 4]);

fn card_key(el: &Element) -> CardKey {
    let f = el.frame;
    (
        el.index,
        [
            f.x.to_bits(),
            f.y.to_bits(),
            f.width.to_bits(),
            f.height.to_bits(),
        ],
    )
}

/// For every page-shaped element of `screen` ([`page_shaped`]), whether an element stacks
/// with it ([`stacks_with`]), in O(n log n) for any layout where the elements of a similar
/// width overlap horizontally (on-screen ones do). Two sweeps, one per side: the
/// candidates in the order of the edge a partner must clear, the possible partners in the
/// order of their own edge, each admitted once and kept by width; a candidate then checks
/// only the admitted ones of a width that can be within [`STACK_MIN_WIDTH_RATIO`] of its
/// own, with the exact [`stacks_with`]. A partner of a width that is not finite never
/// stacks (`x < x + NaN` is false; a ratio against an infinite width is 0 or `NaN`), nor
/// does a candidate of such a width: both are left out. The differential test holds it to
/// the scan it replaced.
fn stacked_cards(screen: &CompactScreen) -> HashMap<CardKey, bool> {
    let mut out: HashMap<CardKey, bool> = HashMap::new();
    let cards: Vec<&Element> = screen
        .elements
        .iter()
        .filter(|e| page_shaped(e, screen))
        .collect();
    if cards.is_empty() {
        return out;
    }
    for c in &cards {
        out.insert(card_key(c), false);
    }
    let partners: Vec<&Element> = screen
        .elements
        .iter()
        .filter(|o| row_family(&o.role) && !o.frame.is_empty() && o.frame.width.is_finite())
        .collect();
    let finite: Vec<&Element> = cards
        .into_iter()
        .filter(|c| c.frame.width.is_finite())
        .collect();
    // Above: `o.max_y <= c.y + tolerance`.
    sweep(
        &finite,
        &partners,
        |c| c.frame.y + STACK_OVERLAP_TOLERANCE,
        |o| o.frame.max_y(),
        false,
        &mut out,
    );
    // Below: `c.max_y <= o.y + tolerance`.
    sweep(
        &finite,
        &partners,
        |c| c.frame.max_y(),
        |o| o.frame.y + STACK_OVERLAP_TOLERANCE,
        true,
        &mut out,
    );
    out
}

/// One side of [`stacked_cards`]: a partner `o` is on that side of card `c` when
/// `edge(o) <= bound(c)` (`below` false) or `edge(o) >= bound(c)` (`below` true). A `NaN`
/// on either side never compares, so it is left out.
fn sweep(
    cards: &[&Element],
    partners: &[&Element],
    bound: impl Fn(&Element) -> f64,
    edge: impl Fn(&Element) -> f64,
    below: bool,
    out: &mut HashMap<CardKey, bool>,
) {
    let order = |a: &f64, b: &f64| {
        if below {
            b.total_cmp(a)
        } else {
            a.total_cmp(b)
        }
    };
    let mut cs: Vec<(f64, &Element)> = cards
        .iter()
        .map(|c| (bound(c), *c))
        .filter(|(b, _)| !b.is_nan())
        .collect();
    cs.sort_by(|a, b| order(&a.0, &b.0));
    let mut ps: Vec<(f64, &Element)> = partners
        .iter()
        .map(|o| (edge(o), *o))
        .filter(|(e, _)| !e.is_nan())
        .collect();
    ps.sort_by(|a, b| order(&a.0, &b.0));
    let admits = |e: f64, b: f64| if below { e >= b } else { e <= b };
    // Admitted partners by width (finite and positive: the bit order is the numeric order).
    let mut by_width: BTreeMap<u64, Vec<&Element>> = BTreeMap::new();
    let mut next = 0usize;
    for (b, c) in cs {
        while let Some((e, o)) = ps.get(next) {
            if !admits(*e, b) {
                break;
            }
            by_width
                .entry(o.frame.width.to_bits())
                .or_default()
                .push(*o);
            next += 1;
        }
        let key = card_key(c);
        if out.get(&key).copied().unwrap_or(false) {
            continue;
        }
        let w = c.frame.width;
        // A superset of the widths within the ratio (rounding included); a width too close
        // to the ends of the float range checks every admitted partner.
        let (lo, hi) = if (1e-300..=1e300).contains(&w) {
            (w * 0.8, w / 0.8)
        } else {
            (0.0, f64::INFINITY)
        };
        let hit = by_width
            .range(lo.to_bits()..=hi.to_bits())
            .flat_map(|(_, os)| os.iter())
            .any(|o| stacks_with(c, o));
        if hit {
            out.insert(key, true);
        }
    }
}

/// Tallest share of the screen height a lone full-width card may take and still be a row
/// (see [`is_list_row`]): a 200 pt row on an 852 pt screen is a row; a lone 420 pt card is
/// a page, three 240 pt rows stacked are a list.
pub(crate) const MAX_LIST_ROW_SHARE: f64 = 0.25;
/// Share of the screen width a page spans (a full-width card).
pub(crate) const PAGE_MIN_WIDTH_SHARE: f64 = 0.9;
/// Width ratio at which an element stacked above or below a tall card makes it a row.
pub(crate) const STACK_MIN_WIDTH_RATIO: f64 = 0.9;
/// Overlap (points) tolerated between rows stacked one above the other.
const STACK_OVERLAP_TOLERANCE: f64 = 1.0;

/// Whether a drag in finger direction `finger` that crosses `el` acts on it. Sideways:
/// adjustable controls (sliders, switches, steppers, slide-to-act controls) and list rows
/// ([`is_list_row`]), whose swipe actions a sideways drag reveals and a long one triggers;
/// not the items of a carousel or grid (a sibling beside them), nor home-screen icons.
/// Vertically: pickers, vertical sliders and slide-to-act controls; rows only scroll.
/// Disabled elements and keyboard keys never react.
fn reacts_to_drag(el: &Element, finger: Direction, r: &Reader<'_>) -> bool {
    if !el.enabled || el.role == Role::Key {
        return false;
    }
    let sideways = matches!(finger, Direction::Left | Direction::Right);
    if sideways {
        is_adjustable(el) || is_list_row(el, r)
    } else {
        match el.role {
            Role::Picker => true,
            Role::Slider => el.frame.height > el.frame.width,
            Role::Switch => false,
            _ => is_adjustable(el),
        }
    }
}

/// The controls whose frame the straight path `from` → `to` touches and that react to a
/// drag in finger direction `finger` ([`reacts_to_drag`]), in screen order. Filtered first,
/// so any number of texts or inert elements on the path cannot crowd a control out.
fn crossed_controls<'a>(
    r: &Reader<'a>,
    from: Point,
    to: Point,
    finger: Direction,
) -> Vec<&'a Element> {
    let (x0, x1) = (from.x.min(to.x), from.x.max(to.x));
    let (y0, y1) = (from.y.min(to.y), from.y.max(to.y));
    r.screen
        .elements
        .iter()
        .filter(|e| {
            let f = e.frame;
            !f.is_empty() && f.x <= x1 && f.max_x() >= x0 && f.y <= y1 && f.max_y() >= y0
        })
        .filter(|e| reacts_to_drag(e, finger, r))
        .collect()
}

/// Risk of a scroll or swipe (see [`classify`]): the drag is computed exactly as the
/// command will make it; the target element's own risk counts for swipes, sideways
/// scrolls and scrolls of adjustable controls, and every control the path crosses that
/// reacts to the drag adds its swipe risk. More than [`MAX_SCANNED_CONTROLS`] such
/// controls is at least [`UNREADABLE_RISK`] (asked, never silently skipped).
fn gesture_risk(
    kind: GestureKind,
    direction: Direction,
    element: Option<u32>,
    r: &Reader<'_>,
) -> RiskCategory {
    let screen = r.screen;
    let finger = finger_direction(kind, direction);
    let sideways = matches!(finger, Direction::Left | Direction::Right);
    let target = match element {
        Some(i) => match screen.get(i) {
            Some(el) => Some(el),
            None => return r.context(None).risk,
        },
        None => None,
    };
    let mut risk = RiskCategory::None;
    if let Some(el) = target {
        let own = kind == GestureKind::Swipe || sideways || is_adjustable(el);
        if own {
            risk = swipe_risk(el, finger, r);
        }
    }
    // Without a computable path (unknown screen size, an element in the system-gesture
    // margin) the runner gets no command at all; nothing more to read.
    if let Ok(g) = drag_gesture(kind, direction, target.map(|e| e.frame), screen) {
        let crossed: Vec<&Element> = crossed_controls(r, g.from, g.to, finger)
            .into_iter()
            .filter(|el| !target.is_some_and(|t| t.index == el.index))
            .collect();
        // Review pass 31 (M2): every crossed control is classified (linear: the context of
        // each is O(1) through the reader); more than the cap also makes it a guess.
        if crossed.len() > MAX_SCANNED_CONTROLS {
            risk = max_risk(risk, UNREADABLE_RISK);
        }
        for el in crossed {
            risk = max_risk(risk, swipe_risk(el, finger, r));
        }
    }
    risk
}

/// Thirteenth review: the control a scroll or swipe actuates, if any (see
/// `crate::actuation`): its element when that element reacts to the drag
/// ([`reacts_to_drag`]) or is button-like (a button, a link, an adjustable or "slide to"
/// control); else the first enabled control on the drag's path that reacts to it (the
/// first review's element-less drag across a pay slider); else the smallest enabled
/// button-like control under the point where the finger lands. `None`: the drag starts on
/// page content with no actionable control under it and crosses none — it only moves the
/// page. The path is the one the runner will make ([`gesture`]); without one (unknown
/// screen size, an element in the system-gesture margin) only the element counts.
pub(crate) fn drag_target(
    kind: GestureKind,
    direction: Direction,
    element: Option<u32>,
    screen: &CompactScreen,
) -> Option<&Element> {
    let r = Reader::new(screen);
    let finger = finger_direction(kind, direction);
    let target = element.and_then(|i| screen.get(i));
    let button_like = |el: &Element| {
        el.enabled
            && el.role != Role::Key
            && (matches!(el.role, Role::Button | Role::Link)
                || el.role.is_menu_item()
                || is_adjustable(el))
    };
    if let Some(el) = target {
        if button_like(el) || reacts_to_drag(el, finger, &r) {
            return Some(el);
        }
    }
    let g = drag_gesture(kind, direction, target.map(|e| e.frame), screen).ok()?;
    if let Some(el) = crossed_controls(&r, g.from, g.to, finger)
        .into_iter()
        .find(|el| !target.is_some_and(|t| t.index == el.index))
    {
        return Some(el);
    }
    screen
        .elements
        .iter()
        .filter(|e| e.frame.contains(g.from) && button_like(e))
        .min_by(|a, b| a.frame.area().total_cmp(&b.frame.area()))
}

/// Risk of swiping on `el`: read like a tap of it (with context); sideways on a list row
/// ([`is_list_row`]) it is at least `Delete`. Vertical swipes on adjustable controls are
/// read like taps too; on other elements they only read their label, since they mostly
/// scroll.
fn swipe_risk(el: &Element, direction: Direction, r: &Reader<'_>) -> RiskCategory {
    let sideways = matches!(direction, Direction::Left | Direction::Right);
    if sideways && is_list_row(el, r) {
        max_risk(RiskCategory::Delete, element_risk(el, r))
    } else if sideways || is_adjustable(el) {
        element_risk(el, r)
    } else {
        let (text, bundle) = (element_text(el), &r.screen.app_bundle_id);
        max_risk(
            match_label_read(&text, &action_tables(bundle)).category,
            crate::lang::risk_of(&text, bundle),
        )
    }
}

/// Review pass 36 (F8): what the gate has worked out about the screen it is deciding on,
/// shared by every reader of that screen during one decision ([`look_scope`]): the context
/// counts, each element's categories and each point's target. Keyed by the screen's
/// address, which cannot change or be reused while the scope borrows it.
#[derive(Default)]
pub(crate) struct LookCache {
    screen: usize,
    tally: Option<Tally>,
    risks: HashMap<usize, ElementRisks>,
    points: HashMap<(u64, u64), (RiskCategory, Option<usize>)>,
    /// Review pass 39: each element's [`cannot_read_in`] (review pass 40: with its reason).
    unread: HashMap<usize, Option<(Unreadable, TextPart)>>,
    /// Review pass 39: each element's signal to the context (with `tally`).
    signals: Option<std::rc::Rc<Vec<Signal>>>,
    /// Review pass 39: each element's tokens ([`element_tokens`]).
    toks: HashMap<usize, std::rc::Rc<Vec<String>>>,
    /// Review pass 39: whether each element holds an intruder ([`intruder_cached`]).
    intruders: HashMap<usize, Option<(Intruder, TextPart)>>,
    /// Review pass 41: how many controls' texts may turn ([`MAX_DRAWN`]).
    drawn: usize,
    /// Whether a word of another language ([`crate::lang`]) may have changed a reading.
    foreign: bool,
    /// [`Context::beyond`].
    beyond: Option<(RiskCategory, bool)>,
}

thread_local! {
    static LOOK: std::cell::RefCell<Vec<LookCache>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// While alive, classifications of `screen` are computed once and shared (see
/// [`LookCache`]). Scopes nest; one for the screen already in scope adds nothing.
pub(crate) struct LookScope<'a> {
    pushed: bool,
    _screen: std::marker::PhantomData<&'a CompactScreen>,
}

/// Opens a [`LookScope`] on `screen`.
pub(crate) fn look_scope(screen: &CompactScreen) -> LookScope<'_> {
    let key = screen as *const CompactScreen as usize;
    let pushed = LOOK
        .with(|l| {
            l.try_borrow_mut().ok().map(|mut v| {
                if v.iter().any(|c| c.screen == key) {
                    false
                } else {
                    v.push(LookCache {
                        screen: key,
                        ..LookCache::default()
                    });
                    true
                }
            })
        })
        .unwrap_or(false);
    LookScope {
        pushed,
        _screen: std::marker::PhantomData,
    }
}

impl Drop for LookScope<'_> {
    fn drop(&mut self) {
        if self.pushed {
            LOOK.with(|l| {
                if let Ok(mut v) = l.try_borrow_mut() {
                    v.pop();
                }
            });
        }
    }
}

/// Notes in every open scope that a word of another language may have changed a reading
/// (which of their screens it is on is not known here).
pub(crate) fn look_foreign() {
    LOOK.with(|l| {
        if let Ok(mut v) = l.try_borrow_mut() {
            for c in v.iter_mut() {
                c.foreign = true;
            }
        }
    });
}

/// What `read` gives when `screen` is read by the English tables alone, if a word of another
/// language may have changed a reading of it ([`look_foreign`]); nothing otherwise. Worked
/// out in a scope of its own, which takes over the texts already cut into words.
pub(crate) fn without_foreign(
    screen: &CompactScreen,
    read: impl FnOnce() -> Vec<RiskCategory>,
) -> Vec<RiskCategory> {
    let key = screen as *const CompactScreen as usize;
    let pushed = LOOK.with(|l| {
        let mut v = l.try_borrow_mut().ok()?;
        let known = v.iter().rev().find(|c| c.screen == key && c.foreign)?;
        let toks = known.toks.clone();
        v.push(LookCache {
            screen: key,
            toks,
            ..LookCache::default()
        });
        Some(())
    });
    if pushed.is_none() {
        return Vec::new();
    }
    let _scope: LookScope<'_> = LookScope {
        pushed: true,
        _screen: std::marker::PhantomData,
    };
    crate::lang::without_tables(read)
}

/// `f` of the cache of `screen` when a scope is open on it.
fn look_get<R>(screen: &CompactScreen, f: impl FnOnce(&LookCache) -> R) -> Option<R> {
    let key = screen as *const CompactScreen as usize;
    LOOK.with(|l| {
        let v = l.try_borrow().ok()?;
        v.iter().rev().find(|c| c.screen == key).map(f)
    })
}

/// Records that the point `(x, y)` of `screen` (a scope open on it) lands on the element
/// with `index` (its first one) with `risk`: a copy of a screen whose point was resolved on
/// the original.
pub(crate) fn look_seed_point(
    screen: &CompactScreen,
    x: f64,
    y: f64,
    risk: RiskCategory,
    index: Option<u32>,
) {
    let at = index.and_then(|i| screen.elements.iter().position(|e| e.index == i));
    if index.is_some() && at.is_none() {
        return;
    }
    look_put(screen, |c| {
        c.points.insert((x.to_bits(), y.to_bits()), (risk, at));
    });
}

/// Updates the cache of `screen` when a scope is open on it.
fn look_put(screen: &CompactScreen, f: impl FnOnce(&mut LookCache)) {
    let key = screen as *const CompactScreen as usize;
    LOOK.with(|l| {
        if let Ok(mut v) = l.try_borrow_mut() {
            if let Some(c) = v.iter_mut().rev().find(|c| c.screen == key) {
                f(c);
            }
        }
    });
}

/// Risk of tapping a normalized point, and the element it lands on.
///
/// The target is the riskiest pressable element under the point (ties: the smallest);
/// its risk decides. With no pressable element there, the target is the largest element
/// under the point and the screen context counts too, since what is really there is
/// unknown.
pub(crate) fn tap_point(
    x: f64,
    y: f64,
    screen: &CompactScreen,
) -> (RiskCategory, Option<&Element>) {
    tap_point_in(x, y, &Reader::new(screen))
}

fn tap_point_in<'a>(x: f64, y: f64, r: &Reader<'a>) -> (RiskCategory, Option<&'a Element>) {
    let screen = r.screen;
    // Review pass 36 (F8): one resolution per point per look.
    let key = (x.to_bits(), y.to_bits());
    if let Some((risk, at)) = look_get(screen, |c| c.points.get(&key).copied()).flatten() {
        return (risk, at.and_then(|k| screen.elements.get(k)));
    }
    let (risk, el) = tap_point_uncached(x, y, r);
    let at = el.and_then(|e| position(screen, e));
    if el.is_none() || at.is_some() {
        look_put(screen, |c| {
            c.points.insert(key, (risk, at));
        });
    }
    (risk, el)
}

fn tap_point_uncached<'a>(x: f64, y: f64, r: &Reader<'a>) -> (RiskCategory, Option<&'a Element>) {
    let screen = r.screen;
    if !(x.is_finite() && y.is_finite()) {
        return (r.context(None).risk, None);
    }
    let p = Point::new(x * screen.size.width, y * screen.size.height);
    // Probe run 134: an element with no known position is never what a point lands on.
    let hits: Vec<&Element> = screen
        .elements
        .iter()
        .filter(|e| screen.reaches(e, p) && !screen.cues.is_unplaced(e.index))
        .collect();
    // Pressable elements first, smallest first (what a finger hits), then capped: texts
    // and containers under the point never use up the window.
    let mut pressable: Vec<&Element> = hits
        .iter()
        .copied()
        .filter(|e| is_pressable(&e.role))
        .collect();
    pressable.sort_by(|a, b| a.frame.area().total_cmp(&b.frame.area()));
    // Review pass 31 (M2): every pressable element under the point is classified (it was the
    // 32 smallest: a denied "Delete account" under 33 small decoys became a question naming
    // a decoy). More than the cap also makes the result a guess (asked, phone only).
    let too_many = pressable.len() > MAX_SCANNED_CONTROLS;
    let best_pressable = pressable
        .into_iter()
        .map(|e| (element_risk(e, r), e))
        .max_by(|(ra, a), (rb, b)| {
            severity(*ra)
                .cmp(&severity(*rb))
                .then(b.frame.area().total_cmp(&a.frame.area()))
        });
    if let Some((risk, el)) = best_pressable {
        let risk = if too_many {
            max_risk(risk, UNREADABLE_RISK)
        } else {
            risk
        };
        return (risk, Some(el));
    }
    let mut risk = r.context(None).risk;
    let others: Vec<&&Element> = hits.iter().filter(|e| !e.role.is_text_input()).collect();
    if others.len() > MAX_SCANNED_CONTROLS {
        risk = max_risk(risk, UNREADABLE_RISK);
    }
    for el in others {
        risk = max_risk(risk, element_risk(el, r));
    }
    let largest = hits
        .iter()
        .max_by(|a, b| a.frame.area().total_cmp(&b.frame.area()))
        .copied();
    (risk, largest)
}

/// Review pass 31 (M2): what lies under a `tap_point` or on a drag's path when more than
/// [`MAX_SCANNED_CONTROLS`] controls are there (the classification read every one of them;
/// the question says how many, names the riskiest found, and is asked phone only).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct ManyControls<'a> {
    /// How many controls (pressable elements under the point, controls the path crosses
    /// that react to it; without a pressable one under a point, the elements there).
    pub count: usize,
    /// The riskiest of them (ties: the first the classification met); `None` when the point
    /// holds no pressable element.
    pub riskiest: Option<&'a Element>,
    /// The action is a drag (a path), not a point.
    pub path: bool,
}

/// Review pass 31 (M2): [`ManyControls`] for `action` on `screen` when the point or path holds
/// more than [`MAX_SCANNED_CONTROLS`] controls (the same sets [`classify`] reads), else `None`.
pub(crate) fn many_controls<'a>(
    action: &Action,
    screen: &'a CompactScreen,
) -> Option<ManyControls<'a>> {
    let r = Reader::new(screen);
    match action {
        Action::TapPoint { x, y } => {
            if !(x.is_finite() && y.is_finite()) {
                return None;
            }
            let p = Point::new(x * screen.size.width, y * screen.size.height);
            let hits: Vec<&Element> = screen
                .elements
                .iter()
                .filter(|e| screen.reaches(e, p) && !screen.cues.is_unplaced(e.index))
                .collect();
            let pressable = hits.iter().filter(|e| is_pressable(&e.role)).count();
            if pressable > MAX_SCANNED_CONTROLS {
                let (_, riskiest) = tap_point_in(*x, *y, &r);
                return Some(ManyControls {
                    count: pressable,
                    riskiest,
                    path: false,
                });
            }
            let others = hits.iter().filter(|e| !e.role.is_text_input()).count();
            (pressable == 0 && others > MAX_SCANNED_CONTROLS).then_some(ManyControls {
                count: others,
                riskiest: None,
                path: false,
            })
        }
        Action::Scroll { direction, element } | Action::Swipe { direction, element } => {
            let kind = if matches!(action, Action::Swipe { .. }) {
                GestureKind::Swipe
            } else {
                GestureKind::Scroll
            };
            let finger = finger_direction(kind, *direction);
            let target = element.and_then(|i| screen.get(i));
            let g = drag_gesture(kind, *direction, target.map(|e| e.frame), screen).ok()?;
            let crossed: Vec<&Element> = crossed_controls(&r, g.from, g.to, finger)
                .into_iter()
                .filter(|el| !target.is_some_and(|t| t.index == el.index))
                .collect();
            if crossed.len() <= MAX_SCANNED_CONTROLS {
                return None;
            }
            // The riskiest by its reading; among equals, the one whose own words carry the
            // risk (a money screen lends every control its context).
            let tables = action_tables(&screen.app_bundle_id);
            let key = |el: &Element| {
                (
                    severity(swipe_risk(el, finger, &r)),
                    severity(match_label(&element_text(el), &tables).category),
                )
            };
            let mut riskiest: Option<(_, &Element)> = None;
            for el in &crossed {
                let k = key(el);
                if riskiest.is_none_or(|(best, _)| k > best) {
                    riskiest = Some((k, el));
                }
            }
            Some(ManyControls {
                count: crossed.len(),
                riskiest: riskiest.map(|(_, e)| e),
                path: true,
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod differential {
    use super::*;
    use jarvis_proto::fixtures::random::{random_compact_screen, random_element, Rng};
    use jarvis_proto::Rect;

    /// [`beside_siblings`] as it was before each element stopped at its first sibling:
    /// every pair within the offset compared.
    fn reference_beside_siblings(screen: &CompactScreen) -> BTreeSet<u32> {
        let mut items: Vec<&Element> = screen
            .elements
            .iter()
            .filter(|e| row_family(&e.role) && !e.frame.is_empty())
            .collect();
        items.sort_by(|a, b| a.frame.y.total_cmp(&b.frame.y));
        let mut out = BTreeSet::new();
        for (k, a) in items.iter().enumerate() {
            for b in items.iter().skip(k.saturating_add(1)) {
                if b.frame.y - a.frame.y > SIBLING_MAX_TOP_OFFSET {
                    break;
                }
                if side_by_side(a, b) {
                    out.insert(a.index);
                    out.insert(b.index);
                }
            }
        }
        out
    }

    /// A grid of cells and buttons, some the same size and some not, tops jittered around
    /// the row's (within and beyond the offset), with stray elements, empty and `NaN` or
    /// infinite frames, and duplicate indices.
    fn grid(seed: u64) -> CompactScreen {
        let mut screen = random_compact_screen(seed);
        let mut r = Rng::new(seed ^ 0x6121D);
        let (cols, rows) = (1 + r.below(30), 1 + r.below(30));
        let (w, h) = (r.f(5.0, 40.0), r.f(5.0, 40.0));
        let mut index = 1u32;
        for row in 0..rows {
            for col in 0..cols {
                let mut e = random_element(&mut r, index, screen.size);
                e.role = if r.chance(70) {
                    Role::Cell
                } else {
                    Role::Button
                };
                let jitter = |r: &mut Rng, span: f64| r.f(-span, span);
                let (dw, dh) = if r.chance(20) {
                    (jitter(&mut r, 8.0), jitter(&mut r, 8.0))
                } else {
                    (0.0, 0.0)
                };
                let gap = if r.chance(10) { -3.0 } else { r.f(0.0, 3.0) };
                e.frame = Rect::new(
                    col as f64 * (w + gap),
                    row as f64 * (h + 1.0) + jitter(&mut r, 2.5),
                    w + dw,
                    h + dh,
                );
                if r.chance(1) {
                    e.frame.y = *r.pick(&[f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.0]);
                }
                screen.elements.push(e);
                index += if r.chance(3) { 0 } else { 1 };
            }
        }
        screen
    }

    /// The new [`beside_siblings`] finds exactly the reference's set on thousands of random
    /// screens and grids, so every classification that reads it is unchanged.
    #[test]
    fn beside_siblings_match_the_reference() {
        let mut found = 0usize;
        for seed in 0..6_000u64 {
            for screen in [random_compact_screen(seed), grid(seed)] {
                let new = beside_siblings(&screen);
                assert_eq!(new, reference_beside_siblings(&screen), "seed {seed}");
                found += new.len();
            }
        }
        assert!(found > 10_000, "{found}");
    }

    /// `is_page` as it was before the twenty-second review (F2): a scan of the whole screen
    /// for each element. The oracle of [`stacked_cards`].
    fn reference_is_page(el: &Element, screen: &CompactScreen) -> bool {
        let (w, h) = (screen.size.width, screen.size.height);
        let known = w.is_finite() && w > 0.0 && h.is_finite() && h > 0.0;
        if !known
            || el.frame.height <= h * MAX_LIST_ROW_SHARE
            || el.frame.width < w * PAGE_MIN_WIDTH_SHARE
        {
            return false;
        }
        !screen.elements.iter().any(|o| {
            let ratio = {
                let (lo, hi) = (
                    o.frame.width.min(el.frame.width),
                    o.frame.width.max(el.frame.width),
                );
                if hi > 0.0 {
                    lo / hi
                } else {
                    0.0
                }
            };
            o.index != el.index
                && row_family(&o.role)
                && !o.frame.is_empty()
                && ratio >= STACK_MIN_WIDTH_RATIO
                && o.frame.x < el.frame.max_x()
                && el.frame.x < o.frame.max_x()
                && (o.frame.max_y() <= el.frame.y + STACK_OVERLAP_TOLERANCE
                    || el.frame.max_y() <= o.frame.y + STACK_OVERLAP_TOLERANCE)
        })
    }

    /// Tall cards and rows near the page shape: widths around the screen's and the ratio's
    /// edge, stacked, overlapping, side by side, off screen, with odd screen sizes, roles
    /// outside the family, `NaN`, infinite and empty frames, and duplicate indices.
    fn cards(seed: u64) -> CompactScreen {
        let mut screen = random_compact_screen(seed);
        let mut r = Rng::new(seed ^ 0xF2_CA4D);
        if r.chance(15) {
            screen.size = *r.pick(&[
                jarvis_proto::Size::new(f64::NAN, 852.0),
                jarvis_proto::Size::new(393.0, f64::INFINITY),
                jarvis_proto::Size::new(3.0, 2.0),
                jarvis_proto::Size::new(1e-310, 1e-310),
                jarvis_proto::Size::new(1e301, 1e301),
            ]);
        }
        let (sw, sh) = (screen.size.width, screen.size.height);
        let (sw, sh) = if sw.is_finite() && sh.is_finite() {
            (sw, sh)
        } else {
            (393.0, 852.0)
        };
        let n = 1 + r.below(60);
        let mut index = 500u32;
        for _ in 0..n {
            let mut e = random_element(&mut r, index, screen.size);
            e.role = r
                .pick(&[
                    Role::Cell,
                    Role::Cell,
                    Role::Button,
                    Role::Button,
                    Role::StaticText,
                ])
                .clone();
            let width = sw * r.f(0.7, 1.2);
            let height = if r.chance(70) {
                sh * r.f(0.2, 0.6)
            } else {
                sh * r.f(0.0, 0.3)
            };
            let x = match r.below(6) {
                0 => sw * r.f(-1.5, 1.5),
                1 => sw * r.below(3) as f64,
                _ => r.f(-4.0, 4.0),
            };
            let y = if r.chance(40) {
                // On a shared line so tops and bottoms meet within the tolerance.
                (sh * 0.25) * r.below(4) as f64 + r.f(-1.5, 1.5)
            } else {
                r.f(-sh, 2.0 * sh)
            };
            e.frame = Rect::new(x, y, width, height);
            if r.chance(3) {
                let odd = *r.pick(&[f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.0, 0.0]);
                match r.below(4) {
                    0 => e.frame.x = odd,
                    1 => e.frame.y = odd,
                    2 => e.frame.width = odd,
                    _ => e.frame.height = odd,
                }
            }
            if r.chance(5) {
                e.frame.width = sw * 0.9;
            }
            screen.elements.push(e);
            index += if r.chance(10) { 0 } else { 1 };
        }
        screen
    }

    /// F2: the cached decision equals the scan it replaced on every element of thousands of
    /// random screens, and both outcomes occur.
    #[test]
    fn stacked_cards_match_the_reference() {
        let (mut pages, mut stacked) = (0usize, 0usize);
        for seed in 0..4_000u64 {
            for screen in [random_compact_screen(seed), cards(seed)] {
                let r = Reader::new(&screen);
                for el in &screen.elements {
                    let old = reference_is_page(el, &screen);
                    assert_eq!(is_page(el, &r), old, "seed {seed}: {el:?}");
                    if old {
                        pages += 1;
                    } else if page_shaped(el, &screen) {
                        stacked += 1;
                    }
                }
            }
        }
        assert!(pages > 1_000 && stacked > 1_000, "{pages} {stacked}");
    }
}

/// Review pass 35: ordinary labels holding digits, symbols, capital `I`s and alternating
/// case classify exactly as before the look-alike readings.
#[cfg(test)]
mod pass35_ordinary_labels {
    use super::*;
    use jarvis_proto::Rect;

    /// Labels real apps use that hold a look-alike candidate (digits beside letters, `@`,
    /// `$`, `|`, `!`, a capital `I` after a lowercase letter, several camel steps) or none.
    const ORDINARY: &[&str] = &[
        "iPhone",
        "WiFi",
        "Wi-Fi",
        "Wi\u{2011}Fi 6",
        "H2O",
        "MP3",
        "MP4",
        "B2B",
        "Top 10",
        "Top10",
        "Top5",
        "Pay42",
        "iOS 26",
        "iOS 26.5",
        "iPadOS",
        "5G",
        "4G LTE",
        "4K",
        "3D Touch",
        "v2",
        "v1.3",
        "24h",
        "1st",
        "2nd",
        "3rd",
        "4th",
        "Win10",
        "x86",
        "A1",
        "A17 Pro",
        "M3 Max",
        "S24 Ultra",
        "Pixel 8",
        "Series 9",
        "Q3 Report",
        "COVID-19",
        "USB-C",
        "H.264",
        "802.11ax",
        "Gate B7",
        "Seat 14A",
        "Flight UA857",
        "Room 101",
        "Route 66",
        "Bus 38",
        "Channel 5",
        "7-Eleven",
        "7Up",
        "3M",
        "R2D2",
        "C3PO",
        "B12",
        "Omega3",
        "Level 3",
        "Gr8",
        "B4",
        "L8r",
        "4ever",
        "1Password",
        "OpenID",
        "PayID",
        "Apple ID",
        "FaceID",
        "TouchID",
        "LinkedIn",
        "McIntosh",
        "YouTube",
        "YouTubeTV",
        "DuckDuckGo",
        "PlayStation 5",
        "AirPodsPro",
        "MacBookAir",
        "iCloud+",
        "eBay",
        "McDonald's",
        "AT&T",
        "Go!",
        "Done!",
        "Hello!",
        "Yahoo!",
        "Hi there!",
        "john@example.com",
        "@handle",
        "$HOME",
        "Home | Settings",
        "Model Number, A3257LL/A",
        "Serial Number, ZJLGNW7555",
        "PageFormatMenuButton",
        "Il y a 5 min",
        "AL",
        "Al Green",
        "10:41",
        "100%",
        "Sum 41",
        "Maroon 5",
        "U2",
        "Blink-182",
        "Send",
        "Delete",
        "Pay $5.00",
        "Buy 1 Get 1",
        "SignIn",
        "LogIn",
    ];

    fn element(role: Role, label: &str) -> Element {
        Element {
            index: 1,
            role,
            label: label.to_owned(),
            value: None,
            placeholder: None,
            frame: Rect::new(16.0, 40.0, 361.0, 36.0),
            enabled: true,
            focused: false,
            selected: false,
            secure: false,
            fingerprint: 1,
        }
    }

    #[test]
    fn ordinary_labels_classify_exactly_as_before() {
        assert!(ORDINARY.len() >= 60, "{}", ORDINARY.len());
        let mut wrong = Vec::new();
        for label in ORDINARY {
            for role in [Role::Button, Role::Cell, Role::Link, Role::StaticText] {
                for bundle in ["com.example.app", "com.apple.Preferences"] {
                    let el = element(role.clone(), label);
                    let screen = CompactScreen {
                        app_bundle_id: bundle.to_owned(),
                        app_name: Some("App".to_owned()),
                        size: jarvis_proto::fixtures::IPHONE_SIZE,
                        keyboard_visible: false,
                        elements: vec![el.clone()],
                        cues: Default::default(),
                    };
                    let r = Reader::new(&screen);
                    let before = element_risk_read(&el, &r);
                    let now = element_risk(&el, &r);
                    let readings = reading_risks(&Action::Tap { element: 1 }, &screen);
                    let extra = readings
                        .iter()
                        .any(|c| *c != RiskCategory::None && *c != before);
                    let tables = action_tables(bundle);
                    let own_before = match_label(label, &tables);
                    let own_now = match_label_read(label, &tables);
                    if now != before || extra || own_before != own_now {
                        wrong.push(format!(
                            "{label:?} {role:?} in {bundle}: {before:?} -> {now:?} \
                             (readings {readings:?}; own {own_before:?} -> {own_now:?})"
                        ));
                    }
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}

/// REAL-6: whether a control of this name plainly navigates: its label *is* words that lead
/// back, away or on ("Back", "Close", "Edit", "Search"), in English or in a language of
/// [`crate::lang`].
pub fn says_it_navigates(label: &str) -> bool {
    let toks = tokens(&crate::text::bounded(label));
    covers_all(&toks, NAVIGATION_PHRASES) || crate::lang::own_words(label, &toks, "").leaves
}

/// REAL-6: whether a control of this name confirms or keeps something ("Save", "Done",
/// "Continue", "Fertig"), in any of these languages. Such a label has a category only where
/// the screen gives it one.
pub fn says_it_confirms(label: &str) -> bool {
    let toks = tokens(&crate::text::bounded(label));
    let said = crate::lang::own_words(label, &toks, "");
    match_label_read(label, &[ACTION_PHRASES]).generic || said.confirms || said.commits
}
