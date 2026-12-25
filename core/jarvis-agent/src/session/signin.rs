//! Signing in, and waiting for what only the owner can do (`ARCHITECTURE.md`, "Signing in").
//!
//! **A sign-in.** A `type` into a password or code field never types. It puts the cursor into
//! the field, and the look after that shows what iOS offers above the keyboard
//! (`jarvis_safety::signin`): one entry, or one the request names, is tapped after one question
//! on the phone; a choice between accounts, or no entry at all, is left to the owner. The
//! owner's yes covers this place, this kind of entry and this account in this task
//! ([`SignInKey`]), and the form's own sign-in button once iOS has filled the form in. It is
//! never kept for a later task.
//!
//! **The owner's part.** A sheet of the system's own (`jarvis_safety::owner_sheet`) is never
//! read, listed or pressed: at whatever look it shows, the session sets aside what that look was
//! for and waits ([`OwnerWait`], `Effect::AwaitOwner`). So it does for a field iOS has nothing
//! for, and for a test that a person is there. A wait takes no step and calls no model; its
//! looks come with the shell's timer; its time is not the task's. When it is over the session
//! goes on from the look that shows it, and what the owner cancelled is not tried again.
//!
//! **Secrets.** What a password or code field holds, and what a suggestion filled into any
//! field, is taken out of the tree before anything reads it ([`Session::hide_secrets`]): the
//! digest, the compact screen, the prompt, the history and the questions are made from what is
//! left, which says only that the field is filled.

use std::hash::{DefaultHasher, Hash, Hasher};

use jarvis_observe::{is_input_assistant, offered};
use jarvis_proto::{OfferKind, OwnerNeed, Rect, Screen, UiNode};
use jarvis_safety::{
    owner_sheet, shown_place, signin, SecretField, Suggestion, INCOMPLETE_SCREEN_WARNING,
    MAX_SUMMARY_CHARS,
};

use super::*;
use crate::state::{FormField, OwnerWait, SecretStep, SignIn, SignInKey, Until};

/// How long a tapped suggestion may show neither a filled form nor a sheet before it counts as
/// come to nothing. Face ID needs no sheet a runner can see (what it shows on a phone is one of
/// the open questions of `docs/spikes/S5-system-ui.md`): this is the time the owner has to look
/// at the phone. An assumption, not measured.
pub const FILL_WAIT_MS: u64 = 30_000;
/// How long the content of a field the owner types into must rest before the session goes on,
/// while the cursor is still in it: longer than the pause between two keys. An assumption, not
/// measured; too short a rest costs one failed sign-in, not a wrong character.
pub const TYPING_REST_MS: u64 = 5_000;
/// How far (points) a field's edges may move between two looks and still be the same field.
const SAME_FRAME: f64 = 2.0;

/// About how many characters of an account's and a site's name a sign-in's question shows: as
/// many as its bound leaves them.
const SIGN_IN_NAMES: [usize; 4] = [80, 40, 20, 8];

/// A flow's `note` as a sentence of a sign-in's question.
fn sign_in_flow(note: &QuestionRow) -> QuestionRow {
    QuestionRow {
        kind: note.kind,
        text: format!(" {}.", note.display_text()),
    }
}

/// Which suggestion a sign-in uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Pick {
    /// This one: the only account offered, or the one the request names.
    One(u32),
    /// The owner's: several accounts, and the request names none of them.
    Owner,
}

/// What a step the owner has to do instead of Jarvis is about.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Handover {
    /// What is needed.
    need: OwnerNeed,
    /// The control it is about.
    element: u32,
}

/// A mark of `text`'s length alone (what the core keeps of a secure field whose content the
/// runner passed on).
fn length_mark(text: &str) -> u32 {
    let mut h = DefaultHasher::new();
    ("length", text.chars().count()).hash(&mut h);
    // The low half of the hash: enough to tell two lengths apart.
    (h.finish() & u64::from(u32::MAX)) as u32
}

/// A mark of `text` itself, for a field that is not secret (yet).
fn content_mark(text: &str) -> u64 {
    let mut h = DefaultHasher::new();
    ("content", text).hash(&mut h);
    h.finish()
}

/// `s` trimmed, unless nothing is left.
fn some(s: Option<&str>) -> Option<&str> {
    s.map(str::trim).filter(|t| !t.is_empty())
}

/// What [`Session::hide_secrets`] found.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Hidden {
    /// The screen has a field whose content is a secret, filled or not.
    pub any: bool,
    /// Something was taken out of the tree, or a field was made a secure one.
    pub changed: bool,
}

/// Masks every number of a code's kind in a bar like the one above the keyboard, but for iOS's
/// own suggestions, which are read and listed without it (`jarvis_observe`'s layout,
/// *Suggestions*). Such a bar can stand alone, with a keyboard that is no part of the screen, and
/// what is drawn outside its frame is listed like any content: its button would be the code
/// itself. Whether anything was masked.
fn hide_loose_codes(screen: &mut Screen) -> bool {
    let coded = |n: &UiNode| {
        [&n.label, &n.value, &n.placeholder]
            .into_iter()
            .flatten()
            .any(|t| signin::without_codes(t).is_some())
    };
    // (node, it lies in such a bar)
    let mut stack = vec![(&screen.root, false)];
    let mut any = false;
    while let Some((n, bar)) = stack.pop() {
        let bar = bar || is_input_assistant(n);
        any |= bar && coded(n);
        stack.extend(n.children.iter().map(|c| (c, bar)));
    }
    if !any {
        return false;
    }
    let own: BTreeSet<usize> = offered(screen).into_iter().map(|(at, _)| at).collect();
    let mut stack = vec![(&mut screen.root, false)];
    // Parents first, as `offered` counts.
    let mut places = 0usize..;
    while let (Some((n, bar)), Some(at)) = (stack.pop(), places.next()) {
        let bar = bar || is_input_assistant(n);
        if bar && !own.contains(&at) {
            for text in [&mut n.label, &mut n.value, &mut n.placeholder] {
                if let Some(masked) = text.as_deref().and_then(signin::without_codes) {
                    *text = Some(masked);
                }
            }
        }
        stack.extend(n.children.iter_mut().rev().map(|c| (c, bar)));
    }
    true
}

fn near(a: &Rect, b: &Rect) -> bool {
    !a.is_empty()
        && (a.x - b.x).abs() <= SAME_FRAME
        && (a.y - b.y).abs() <= SAME_FRAME
        && (a.width - b.width).abs() <= SAME_FRAME
        && (a.height - b.height).abs() <= SAME_FRAME
}

impl Pending {
    /// Whether the owner was asked about this step on this phone: a sheet it brings up is no
    /// surprise to them.
    pub(super) fn owner_knows(&self) -> bool {
        self.asked.is_some() || matches!(self.secret, Some(SecretStep::Fill(_)))
    }
}

impl FormField {
    /// Whether a field with this identifier, name and frame is this one: any of the three is
    /// enough. A page that shows a password in clear keeps the field's place or its name, and
    /// taking a field for this one only ever hides more.
    fn is(&self, identifier: Option<&str>, name: Option<&str>, frame: &Rect) -> bool {
        let same = |a: &Option<String>, b: Option<&str>| a.is_some() && a.as_deref() == some(b);
        same(&self.identifier, identifier) || same(&self.name, name) || near(&self.frame, frame)
    }

    fn of(input: &RawInput) -> FormField {
        let owned = |s: Option<&str>| some(s).map(str::to_owned);
        FormField {
            identifier: owned(input.identifier.as_deref()),
            name: owned(input.label.as_deref()).or_else(|| owned(input.placeholder.as_deref())),
            frame: input.frame,
            secure: input.secure,
            mark: match input.filled {
                Some(m) => Some(u64::from(m)),
                None => input.value.as_deref().map(content_mark),
            },
        }
    }

    fn is_input(&self, input: &RawInput) -> bool {
        self.is(
            input.identifier.as_deref(),
            some(input.label.as_deref()).or_else(|| some(input.placeholder.as_deref())),
            &input.frame,
        )
    }
}

impl Session {
    // ---------------------------------------------------------------------------------
    // Secrets.
    // ---------------------------------------------------------------------------------

    /// Takes every secret out of `screen` before anything reads it, digest included: what a
    /// field for a password or a one-time code holds (`signin::holds_secret`), and what a
    /// suggestion (or the owner, while the session waited for them) put into any field of a
    /// sign-in form of this app in this task — also when the page shows the password in clear,
    /// or the form again. Such a field is a secure field from here on: only that it is filled
    /// is left.
    pub(super) fn hide_secrets(&self, screen: &mut Screen) -> Hidden {
        let app = screen.app_bundle_id.trim().to_lowercase();
        let form = self.forms.get(&app).map_or(&[][..], Vec::as_slice);
        let typed = self.act.here(&app);
        // iOS offers a one-time code for a code field only, whatever that is called and in
        // whatever language: the one with the cursor in it.
        let for_code = offered(screen).iter().any(|(_, k)| *k == OfferKind::Code);
        let codes = hide_loose_codes(screen);
        let mut hidden = Hidden {
            any: codes,
            changed: codes,
        };
        // A browser's own address field is on no page's form. It names the site, and it changes
        // when a site sends one on after the password: hidden, every site of the rest of the
        // task would be one place (FLO-4).
        let browser = jarvis_safety::is_browser(&app);
        let mut stack: Vec<(&mut UiNode, bool)> = vec![(&mut screen.root, false)];
        while let Some((n, in_page)) = stack.pop() {
            let in_page = in_page || n.role == Role::WebView;
            let address = browser && !in_page && jarvis_safety::address_like(n);
            let secret = signin::holds_secret(n)
                || (for_code && n.focused && n.role.is_text_input())
                || (n.role.is_text_input()
                    && !address
                    && form.iter().any(|f| {
                        f.is(
                            n.identifier.as_deref(),
                            some(n.label.as_deref()).or_else(|| some(n.placeholder.as_deref())),
                            &n.frame,
                        ) && (f.secure
                            || signin::field_content(n).is_some_and(|v| {
                                f.mark != Some(content_mark(v))
                                    && !typed.iter().any(|t| t.text == v)
                            }))
                    }));
            if secret {
                hidden.any = true;
                let held = signin::field_content(n).map(length_mark);
                if held.is_some() || !n.secure || !n.children.is_empty() {
                    hidden.changed = true;
                    n.filled = n.filled.or(held);
                    n.secure = true;
                    signin::empty_field(n);
                }
            }
            stack.extend(n.children.iter_mut().map(|c| (c, in_page)));
        }
        hidden
    }

    /// The text inputs of the current screen as fields of a sign-in form.
    fn form_fields(&self) -> Vec<FormField> {
        self.current.inputs.iter().map(FormField::of).collect()
    }

    /// A field iOS offered a code for stays a code field for the rest of the task, also once the
    /// offer is gone and the code is in it ([`Self::hide_secrets`]).
    pub(super) fn remember_code_field(&mut self) {
        if !self.offers_code() {
            return;
        }
        let Some(at) = self.focused_field().map(|e| e.fingerprint) else {
            return;
        };
        let field = self
            .current
            .inputs
            .iter()
            .find(|i| i.fingerprint == Some(at))
            .map(FormField::of);
        let app = self.current.screen.app_bundle_id.trim().to_lowercase();
        let known = self.forms.entry(app).or_default();
        known.extend(field.filter(|f| !known.contains(f)));
    }

    /// Whether iOS offers a one-time code above the keyboard.
    fn offers_code(&self) -> bool {
        let code = |(_, s): &(u32, Suggestion)| s.kind == OfferKind::Code;
        self.current.suggestions.iter().any(code)
    }

    /// Remembers the current screen's fields as a form iOS or the owner is about to fill in:
    /// what they put there is hidden for the rest of the task ([`Self::hide_secrets`]).
    pub(super) fn remember_form(&mut self) {
        let fields = self.form_fields();
        let app = self.current.screen.app_bundle_id.trim().to_lowercase();
        let known = self.forms.entry(app).or_default();
        for f in fields {
            if !known.contains(&f) {
                known.push(f);
            }
        }
    }

    /// `action` without the text the model gave for a field it does not type into: the text is
    /// never recorded, shown or sent (it may be a password from the request), and the model's
    /// reply with it does not come back in a later prompt.
    pub(super) fn without_secret(&mut self, action: Action) -> Action {
        match action {
            Action::Type {
                element, ref text, ..
            } if action_target(&action, &self.current.screen).is_some_and(|e| e.secure) => {
                if !text.is_empty() {
                    self.recorder.meant_for_a_secret_field(text);
                    self.start_afresh();
                }
                Action::Type {
                    element,
                    text: String::new(),
                    submit: false,
                }
            }
            other => other,
        }
    }

    // ---------------------------------------------------------------------------------
    // A sign-in.
    // ---------------------------------------------------------------------------------

    /// The suggestion of iOS's own that `action` taps, if it taps one (every other touch on one
    /// is refused: [`Self::sign_in_step`]).
    pub(super) fn suggestion_at(&self, action: &Action) -> Option<&(u32, Suggestion)> {
        let Action::Tap { element } = action else {
            return None;
        };
        self.current.suggestions.iter().find(|(n, _)| n == element)
    }

    /// The field with the cursor in it.
    fn focused_field(&self) -> Option<&Element> {
        self.current
            .screen
            .elements
            .iter()
            .find(|e| e.focused && e.role.is_text_input())
    }

    /// The places a suggestion fills into: those of the field with the cursor, or every place
    /// on the screen when no field shows it.
    fn sign_in_places(&self) -> Vec<FlowContext> {
        match self.focused_field() {
            Some(e) => self.places.destinations(
                &Action::Tap { element: e.index },
                &self.current.screen,
                Some(&self.tree()),
            ),
            None => self.places.every(),
        }
    }

    /// The places `gate`'s input goes to when it taps a suggestion.
    pub(super) fn suggestion_places(&self, gate: &Action) -> Option<Vec<FlowContext>> {
        self.suggestion_at(gate).map(|_| self.sign_in_places())
    }

    /// The name of the place a suggestion fills into, as the phone gives it.
    fn sign_in_place_name(&self) -> String {
        let places = self.sign_in_places();
        self.flow_name(places.first().unwrap_or(&self.here))
    }

    /// The sign-in `gate` starts, when it taps a suggestion.
    pub(super) fn sign_in_of(&self, gate: &Action) -> Option<SignIn> {
        let (_, s) = self.suggestion_at(gate)?;
        Some(SignIn {
            key: SignInKey {
                place: place_key(&self.sign_in_places()),
                kind: s.kind,
                account: s.account.as_deref().map(|a| a.trim().to_lowercase()),
            },
            what: self.safe_text(&s.what(), MAX_WHAT_CHARS),
            place: place_text(&self.sign_in_place_name()),
            field: self.focused_field().map(|e| e.fingerprint),
            before: self.form_fields(),
            sheet: false,
            waited: false,
            last_look: false,
        })
    }

    /// Whether the owner's yes to a sign-in in this task covers `gate`, which is asked as
    /// `asked`: the same suggestion in the same place, or the button that sends the form.
    pub(super) fn covered_by_sign_in(&self, gate: &Action, asked: RiskCategory) -> bool {
        match self.sign_in_of(gate) {
            // (Not on a screen that was not read to its end, where every touch asks: FLO-6.)
            Some(s) => self.current.source == ScreenSource::Typed && self.sign_ins.contains(&s.key),
            None => self.covers_sign_in_button(gate, asked),
        }
    }

    /// Which of the suggestions of `kinds` a sign-in uses; `None` when there is none.
    fn pick(&self, kinds: &[OfferKind]) -> Option<Pick> {
        let offered: Vec<&(u32, Suggestion)> = self
            .current
            .suggestions
            .iter()
            .filter(|(_, s)| kinds.contains(&s.kind))
            .collect();
        let first = offered.first()?;
        let account = |s: &Suggestion| s.account.as_deref().map(|a| a.trim().to_lowercase());
        let accounts: BTreeSet<Option<String>> = offered.iter().map(|(_, s)| account(s)).collect();
        // One account, however many entries it has (a password and a passkey): iOS's first.
        if accounts.len() == 1 {
            return Some(Pick::One(first.0));
        }
        let named: BTreeSet<Option<String>> = accounts
            .into_iter()
            .filter(|a| a.as_deref().is_some_and(|a| self.request_names(a)))
            .collect();
        match (named.first(), named.len()) {
            (Some(one), 1) => offered
                .iter()
                .find(|(_, s)| account(s) == *one)
                .map(|(i, _)| Pick::One(*i)),
            _ => Some(Pick::Owner),
        }
    }

    /// Whether the request names `account`. The words of a task from a paired device or the
    /// microphone count too: the question on the phone shows the account all the same.
    fn request_names(&self, account: &str) -> bool {
        let args = self.config.skill.iter().flat_map(|s| s.args.values());
        std::iter::once(&self.task.text)
            .chain(args)
            .any(|t| signin::names_account(t, account))
    }

    /// The kinds of entry iOS offers for `field`, and what the owner is asked for when it
    /// offers none.
    fn wanted(&self, field: &Element) -> (&'static [OfferKind], OwnerNeed) {
        let identifier = self
            .current
            .inputs
            .iter()
            .find(|i| i.fingerprint == Some(field.fingerprint))
            .and_then(|i| i.identifier.as_deref());
        let names = [
            Some(field.label.as_str()),
            field.placeholder.as_deref(),
            identifier,
        ];
        let code = field.focused && self.offers_code();
        match signin::secret_field(names) {
            Some(SecretField::Code) => (&[OfferKind::Code], OwnerNeed::Code),
            None if code => (&[OfferKind::Code], OwnerNeed::Code),
            Some(SecretField::Password) | None => (
                &[OfferKind::Password, OfferKind::Passkey],
                OwnerNeed::Password,
            ),
        }
    }

    /// What becomes of a step of a sign-in before it is gated: `Ok(None)` for every other step,
    /// and for the tap on the one suggestion a sign-in uses (which the gate asks about).
    pub(super) fn sign_in_step(&self, action: &Action) -> Result<Option<Prepared>, Reject> {
        let screen = &self.current.screen;
        if signin::offer_touched(action, screen).is_some() && !matches!(action, Action::Tap { .. })
        {
            return Err(Reject::NotDone(prompt::RESULT_OFFER_TAP_ONLY.to_owned()));
        }
        if let Some((index, s)) = self.suggestion_at(action) {
            if let Some(sign_in) = self.sign_in_of(action) {
                if self.sign_ins_refused.contains(&sign_in.key) {
                    return Err(Reject::Blocked(format!(
                        "the owner did not let Jarvis sign in to {} with {}",
                        sign_in.place, sign_in.what
                    )));
                }
            }
            let picked = match self.pick(&[s.kind]) {
                Some(Pick::One(i)) => i,
                Some(Pick::Owner) | None => {
                    // The field the owner's choice goes into: the one with the cursor, else
                    // the first password field.
                    let field = self
                        .focused_field()
                        .or_else(|| screen.elements.iter().find(|e| e.secure));
                    return Ok(Some(Prepared::Owner(Handover {
                        need: OwnerNeed::Account,
                        element: field.map_or(*index, |e| e.index),
                    })));
                }
            };
            let same = self
                .current
                .suggestions
                .iter()
                .find(|(i, _)| *i == picked)
                .is_some_and(|(_, p)| p.account == s.account);
            if !same {
                return Err(Reject::NotDone(prompt::RESULT_OTHER_ACCOUNT.to_owned()));
            }
            return Ok(None);
        }
        if let Action::Type { .. } = action {
            if let Some(e) = action_target(action, screen).filter(|e| e.secure) {
                return Ok(Some(Prepared::Secret { element: e.index }));
            }
        }
        if let Some(e) = action_target(action, screen) {
            if self.closed_sheets.contains(&closed_key(action, e, screen)) {
                return Err(Reject::Blocked(format!(
                    "the owner closed what \"{}\" opened",
                    clean(&e.label, 60)
                )));
            }
        }
        if let Action::Tap { element } | Action::LongPress { element, .. } = action {
            if let Some(e) = screen.get(*element) {
                if signin::captcha_control(e) {
                    return Ok(Some(Prepared::Owner(Handover {
                        need: OwnerNeed::Captcha,
                        element: e.index,
                    })));
                }
                if signin::asks_to_keep_password(screen)
                    && in_alert(action, screen, Some(&self.tree()))
                {
                    return Ok(Some(Prepared::Owner(Handover {
                        need: OwnerNeed::SavePassword,
                        element: e.index,
                    })));
                }
            }
        }
        if let Action::AskUser { question } = action {
            if signin::asks_for_secret(question) {
                return Err(Reject::NotDone(prompt::RESULT_ASKS_SECRET.to_owned()));
            }
        }
        Ok(None)
    }

    /// What the owner has to know before a password or a code goes into the place in front: that
    /// nobody can tell whose page it is, and that the request does not ask for it (nor names one
    /// of `accounts`). Said in the question about iOS's suggestion and in the wait for what they
    /// type themselves: where iOS has nothing saved, the page may be the wrong one.
    fn place_and_request_warnings(
        &self,
        kind: OfferKind,
        accounts: &[&str],
    ) -> [Option<&'static str>; 2] {
        let unknown = matches!(
            self.sign_in_places().first(),
            Some(
                FlowContext::SiteUnreadable(_)
                    | FlowContext::Embedded { .. }
                    | FlowContext::NestedWeb(_)
                    | FlowContext::UnreadableScreen(_)
            )
        );
        let owner = self.owner_texts();
        let asked = signin::asks_for(&owner, kind, None)
            || accounts
                .iter()
                .any(|a| signin::asks_for(&owner, kind, Some(a)));
        [
            unknown.then_some(" Careful: Jarvis cannot tell whose page this is."),
            (!asked).then_some(match kind {
                OfferKind::Code => " Your request does not mention a code.",
                _ => " Your request does not ask to sign in.",
            }),
        ]
    }

    /// The question about the sign-in a tap on suggestion `s` starts. The place is named as the
    /// phone names it (the app, or the site in the browser's address field), the account as
    /// iOS's own bar does.
    ///
    /// Review pass 41: an app can draw a bar like the system's, so what the bar says stands in
    /// quotes (F4); and the names are cut, never Jarvis's words, until the question keeps the
    /// bound every other one has (d). A flow whose note has no room is left out: it is asked
    /// alone first ([`Session::asked_flow`]).
    pub(super) fn sign_in_question(
        &self,
        s: &Suggestion,
        flow: Option<&FlowAsk>,
    ) -> Vec<QuestionRow> {
        let mut rows = Vec::new();
        for names in SIGN_IN_NAMES {
            rows = self.sign_in_rows(s, flow, names);
            if render_rows(&rows).chars().count() <= MAX_SUMMARY_CHARS {
                return rows;
            }
        }
        rows.retain(|r| r.kind != QuestionRowKind::Flow);
        rows
    }

    /// [`Self::sign_in_question`] with about `names` characters of each name.
    fn sign_in_rows(
        &self,
        s: &Suggestion,
        flow: Option<&FlowAsk>,
        names: usize,
    ) -> Vec<QuestionRow> {
        let row = |kind, text: String| QuestionRow { kind, text };
        let place = self.sign_in_place_name();
        let shown = place_text(&place);
        let masked = |t: &String| mask(t, &self.memory.profile);
        let what = Suggestion {
            account: s.account.as_ref().map(masked),
            ..s.clone()
        }
        .asked(names);
        let mut rows = Vec::new();
        // Review pass 30 (M1): what every question about a touch begins with on a screen that
        // was not read completely (FLO-6: this one did not).
        if self.current.source == ScreenSource::Incomplete {
            rows.push(row(
                QuestionRowKind::Warning,
                INCOMPLETE_SCREEN_WARNING.to_owned(),
            ));
        }
        rows.push(row(
            QuestionRowKind::Action,
            match s.kind {
                OfferKind::Password | OfferKind::Passkey => {
                    format!("Sign in to {shown} with {what}?")
                }
                OfferKind::Code => format!("Fill in {what} iOS offers for {shown}?"),
            },
        ));
        let flow_row = flow.map(|f| sign_in_flow(&f.note));
        // Asked for the flow alone, it says what goes where; the sign-in has its own question.
        if flow.is_some_and(|f| f.only) {
            rows.extend(flow_row);
            return rows;
        }
        let account = s.account.as_deref();
        let [whose, not_asked] = self.place_and_request_warnings(s.kind, account.as_slice());
        rows.extend(whose.map(|w| row(QuestionRowKind::Warning, w.to_owned())));
        // A password goes into every password field of the form, drawn or not.
        if s.kind == OfferKind::Password && !self.current.screen.elements.iter().any(|e| e.secure) {
            rows.push(row(
                QuestionRowKind::Warning,
                " Careful: no password field is to be seen here; the password may go into a hidden one."
                    .to_owned(),
            ));
        }
        rows.extend(not_asked.map(|w| row(QuestionRowKind::Warning, w.to_owned())));
        if let Some(site) = s
            .site
            .as_deref()
            .filter(|site| !place.eq_ignore_ascii_case(site.trim()))
        {
            rows.push(row(
                QuestionRowKind::Note,
                format!(" iOS has it saved for {}.", quoted_text(site, names)),
            ));
        }
        if s.kind == OfferKind::Password {
            rows.push(row(
                QuestionRowKind::Note,
                " This covers the form's own sign-in button too.".to_owned(),
            ));
        }
        rows.extend(flow_row);
        rows
    }

    /// The row of a flow's `note` in the question about `gate`: a sign-in's question is made of
    /// whole sentences.
    pub(super) fn flow_row(&self, gate: &Action, note: &QuestionRow) -> QuestionRow {
        match self.suggestion_at(gate) {
            Some(_) => sign_in_flow(note),
            None => note.clone(),
        }
    }

    /// Whether the owner's yes to a sign-in covers pressing `gate`: the sign-in button of a form
    /// iOS filled in after that yes, in the same place, that nothing makes riskier than sending
    /// the form (`asked`: what the gate would ask it as).
    fn covers_sign_in_button(&self, gate: &Action, asked: RiskCategory) -> bool {
        let Action::Tap { element } = gate else {
            return false;
        };
        let screen = &self.current.screen;
        let place = place_key(&self.places.destinations(gate, screen, Some(&self.tree())));
        matches!(
            asked,
            RiskCategory::AccountChange | RiskCategory::SendMessage | RiskCategory::Credential
        ) && self.current.source == ScreenSource::Typed
            && screen.get(*element).is_some_and(signin::sign_in_button)
            && !screen.cues.filled.is_empty()
            && self.signed_in.iter().any(|k| k.place == place)
    }

    /// The model chose to type into a field it does not type into (a password's, a code's, one
    /// iOS filled in): put the cursor there, then use what iOS offers or leave it to the owner.
    pub(super) fn enter_secret(
        &mut self,
        now: u64,
        element: u32,
        action: &Action,
        source: Source,
    ) -> Out {
        let Some(field) = self.current.screen.get(element).cloned() else {
            return self.decide(now);
        };
        // Filled already: once the model is told to go on; when it comes back to the field (a
        // rejected password), the field is the owner's.
        if self.current.screen.cues.is_filled(element) {
            if self.told_filled.insert(field.fingerprint) {
                return self.reject(now, action, source, prompt::RESULT_ALREADY_FILLED);
            }
            return self.leave_field(now, &field, self.wanted(&field).1, false);
        }
        // A code; the text for a password is gone already ([`Self::without_secret`]).
        if let Action::Type { text, .. } = action {
            self.recorder.meant_for_a_secret_field(text);
        }
        if field.focused {
            // The model's step becomes the tap on the suggestion: one step, not two.
            if matches!(self.pick(self.wanted(&field).0), Some(Pick::One(_))) {
                self.budget.refund_step();
            }
            return self.fill_in(now, &field, source);
        }
        let tap = Action::Tap { element };
        let mut prepared = self.prepare(&tap, source);
        if let Ok(
            Prepared::Execute(p) | Prepared::Confirm(p, _) | Prepared::FirstUse { pending: p, .. },
        ) = &mut prepared
        {
            p.secret = Some(SecretStep::Focus {
                field: field.fingerprint,
            });
        }
        self.dispatch(now, &tap, source, prepared)
    }

    /// The field `pending` put the cursor into and was about to type into, when the look after
    /// that shows that it is one for a code (iOS offers one for it): nothing is typed, and what
    /// was done is the tap. The text the model gave for it is recorded nowhere.
    pub(super) fn turned_secret(&mut self, now: u64, pending: &Pending) -> Option<Out> {
        let Action::Type {
            element: Some(element),
            ..
        } = pending.gate
        else {
            return None;
        };
        let field = self.current.screen.get(element).filter(|e| e.secure)?;
        let field = field.fingerprint;
        let tap = Action::Tap { element };
        let mut tapped = pending.clone();
        tapped.described = describe(&tap, &self.current.safe);
        tapped.action = tap.clone();
        tapped.gate = tap.clone();
        tapped.stage = Stage::Whole;
        tapped.check = None;
        self.last_action = Some(tap);
        self.start_afresh();
        Some(self.after_secret_focus(now, tapped, field))
    }

    /// The look after the tap that puts the cursor into a field Jarvis does not type into. iOS
    /// draws its suggestions after the keyboard, so a look without either is repeated once.
    pub(super) fn after_secret_focus(&mut self, now: u64, mut pending: Pending, field: u64) -> Out {
        let Some(el) = self.current.screen.find_by_fingerprint(field).cloned() else {
            self.record_failure(&pending, prompt::RESULT_FOCUS_MOVED);
            return self.decide(now);
        };
        // Runner text does not say where the cursor is.
        let focused = el.focused || self.current.source == ScreenSource::RunnerText;
        let offered = self.pick(self.wanted(&el).0).is_some();
        if !(focused && offered) && !pending.settle_looked {
            pending.settle_looked = true;
            pending.secret = Some(SecretStep::Focus { field });
            if let Some(out) = self.verify_settle(&pending) {
                return out;
            }
        }
        if !focused {
            self.record_failure(&pending, prompt::RESULT_FOCUS_NOT_TAKEN);
            return self.decide(now);
        }
        // The whole step is the owner's part: a routine does not put the cursor there and then
        // leave the rest to the model.
        self.hand_back();
        self.record_success(&pending, prompt::RESULT_CURSOR_PLACED, None, String::new());
        if let Some(stop) = self.budget_stop(now) {
            return stop;
        }
        self.fill_in(now, &el, pending.source)
    }

    /// With the cursor in `field`: tap the suggestion a sign-in uses, or leave the field to the
    /// owner.
    fn fill_in(&mut self, now: u64, field: &Element, source: Source) -> Out {
        let (kinds, need) = self.wanted(field);
        match self.pick(kinds) {
            Some(Pick::One(element)) => {
                // Not the row the model named.
                self.named = None;
                self.propose(now, Action::Tap { element }, source)
            }
            Some(Pick::Owner) => self.leave_field(now, field, OwnerNeed::Account, false),
            None => self.leave_field(now, field, need, true),
        }
    }

    /// The look after a tap on iOS's suggestion: the form is filled in (or gone: signed in),
    /// or nothing shows yet. That is the time Face ID takes, so after one settle look the
    /// session waits for the owner; when that wait is over (a sheet came and went, or
    /// [`FILL_WAIT_MS`] passed without one) one more look decides — the sheet closes before the
    /// form is filled in.
    pub(super) fn after_fill(
        &mut self,
        now: u64,
        mut pending: Pending,
        mut sign_in: Box<SignIn>,
    ) -> Out {
        let filled = self.filled_since(&sign_in);
        if filled || self.form_gone(&sign_in) {
            self.signed_in.insert(sign_in.key.clone());
            self.hand_back();
            let (result, change) = if filled {
                (prompt::filled_in(&sign_in.what), None)
            } else {
                let change =
                    describe_change(&pending.action, &pending.before_safe, &self.current.safe);
                (format!("ok; iOS used {}", sign_in.what), Some(change))
            };
            self.record_success(&pending, &result, change, String::new());
            return self.decide(now);
        }
        let looked = if sign_in.waited {
            std::mem::replace(&mut sign_in.last_look, true)
        } else {
            std::mem::replace(&mut pending.settle_looked, true)
        };
        if !looked {
            pending.secret = Some(SecretStep::Fill(sign_in.clone()));
            if let Some(out) = self.verify_settle(&pending) {
                return out;
            }
        }
        if sign_in.waited {
            return self.fill_failed(now, &pending, &sign_in);
        }
        let place = sign_in.place.clone();
        pending.secret = Some(SecretStep::Fill(sign_in));
        self.start_wait(
            now,
            OwnerWait {
                need: OwnerNeed::Identity,
                base: OwnerNeed::Identity,
                app: pending.before.app_bundle_id.clone(),
                place,
                unexpected: false,
                no_offer: false,
                // Said in the question they have just answered.
                warnings: String::new(),
                until: Until::Filled,
                sheet: false,
                then: Box::new(ObservePurpose::Verify(Box::new(pending))),
            },
        )
    }

    /// Nothing came of a tapped suggestion: the owner closed the sheet, or did not confirm. The
    /// same sign-in is not tried again in this task.
    fn fill_failed(&mut self, now: u64, pending: &Pending, s: &SignIn) -> Out {
        if pending.unanswered && !s.sheet {
            // The tap may never have reached the phone: that is no "no" of the owner's, and the
            // same sign-in may be chosen again under their yes.
            self.record_unanswered(pending, false);
            return self.decide(now);
        }
        self.sign_ins.remove(&s.key);
        self.sign_ins_refused.insert(s.key.clone());
        self.evidence
            .declined(format!("signing in to {}", s.place), Weight::Did);
        self.record_failure(pending, &prompt::fill_refused(s.sheet));
        self.decide(now)
    }

    /// Whether a field of the form was filled in since `s` was tapped.
    fn filled_since(&self, s: &SignIn) -> bool {
        self.current.inputs.iter().any(|i| {
            i.filled.is_some()
                && s.before
                    .iter()
                    .any(|f| f.is_input(i) && f.mark != i.filled.map(u64::from))
        })
    }

    /// Whether the look shows nothing at all, and so says nothing of a form: the app's own tree is
    /// bare while a sheet lies over it that is not on the list of sheets (iOS 27.2: the list of
    /// saved passwords, which the process of the in-app browser draws).
    fn shows_nothing(&self) -> bool {
        self.current.screen.elements.is_empty()
    }

    /// Whether the form `s` was tapped for is no longer on the screen.
    fn form_gone(&self, s: &SignIn) -> bool {
        !s.before.is_empty()
            && !self.shows_nothing()
            && !self
                .current
                .inputs
                .iter()
                .any(|i| s.before.iter().any(|f| f.is_input(i)))
    }

    /// The owner said yes to `pending`'s question about its risk: the sign-in it starts is
    /// allowed in this task.
    pub(super) fn risk_approved(&mut self, pending: &Pending) {
        if let Some(SecretStep::Fill(s)) = &pending.secret {
            self.sign_ins.insert(s.key.clone());
        }
    }

    /// The owner said no to the sign-in `secret` starts.
    pub(super) fn sign_in_declined(&mut self, secret: Option<&SecretStep>) {
        if let Some(SecretStep::Fill(s)) = secret {
            self.guarded = true;
            self.sign_ins_refused.insert(s.key.clone());
        }
    }

    /// The suggestion the owner approved is gone from the screen, the form is not: the keyboard
    /// closed while they answered in Jarvis. The cursor goes back into the field once, and the
    /// approval still covers the same suggestion there; `None` when that is not what happened.
    pub(super) fn refocus(&mut self, now: u64, pending: &Pending) -> Option<Out> {
        let Some(SecretStep::Fill(s)) = &pending.secret else {
            return None;
        };
        let same_app = self
            .current
            .screen
            .app_bundle_id
            .eq_ignore_ascii_case(&pending.bound.app_bundle_id);
        let field = self.current.screen.find_by_fingerprint(s.field?)?;
        if !same_app || !self.current.suggestions.is_empty() || self.refocused.contains(&s.key) {
            return None;
        }
        let element = field.index;
        self.refocused.insert(s.key.clone());
        // The step was not carried out: it is counted once, when it is.
        self.budget.refund_step();
        Some(self.enter_secret(now, element, &Action::Tap { element }, pending.source))
    }

    // ---------------------------------------------------------------------------------
    // Waiting for the owner.
    // ---------------------------------------------------------------------------------

    /// What the screen in front asks of the owner alone, when it is a sheet of the system's.
    pub(super) fn sheet_on(screen: &Screen) -> Option<OwnerNeed> {
        owner_sheet(screen)
    }

    /// The recording ends where the owner's part begins: a replay goes that far and no further.
    pub(super) fn hand_back(&mut self) {
        self.recorder.owners_part();
    }

    /// Leaves `field` to the owner: they type into it (or choose what iOS offers), the session
    /// goes on when it is filled in.
    fn leave_field(&mut self, now: u64, field: &Element, need: OwnerNeed, no_offer: bool) -> Out {
        self.remember_form();
        let at = self
            .current
            .inputs
            .iter()
            .find(|i| i.fingerprint == Some(field.fingerprint))
            .map(FormField::of);
        let field = at.unwrap_or_else(|| FormField {
            identifier: None,
            name: Some(field.label.clone()),
            frame: field.frame,
            secure: true,
            mark: None,
        });
        self.hand_back();
        let place = self.sign_in_place_name();
        let kind = if need == OwnerNeed::Code {
            OfferKind::Code
        } else {
            OfferKind::Password
        };
        let accounts: Vec<&str> = self
            .current
            .suggestions
            .iter()
            .filter_map(|(_, s)| s.account.as_deref())
            .collect();
        let warnings = self.place_and_request_warnings(kind, &accounts);
        self.start_wait(
            now,
            OwnerWait {
                need,
                base: need,
                app: self.current.screen.app_bundle_id.clone(),
                place: place_text(&place),
                unexpected: false,
                no_offer,
                warnings: warnings.into_iter().flatten().collect(),
                until: Until::Typed {
                    field: Box::new(field),
                    seen: None,
                },
                sheet: false,
                then: Box::new(ObservePurpose::Decide),
            },
        )
    }

    /// A step only the owner can do: a choice between accounts, a test that a person is there.
    pub(super) fn leave_to_owner(&mut self, now: u64, step: &Handover) -> Out {
        let Some(el) = self.current.screen.get(step.element).cloned() else {
            return self.decide(now);
        };
        if step.need == OwnerNeed::Account {
            return self.leave_field(now, &el, step.need, false);
        }
        self.hand_back();
        let place = self.target_place_name(&Action::Tap {
            element: step.element,
        });
        self.start_wait(
            now,
            OwnerWait {
                need: step.need,
                base: step.need,
                app: self.current.screen.app_bundle_id.clone(),
                place: place_text(&place),
                unexpected: false,
                no_offer: false,
                warnings: String::new(),
                until: Until::Changed {
                    fingerprint: el.fingerprint,
                    was: (el.value.clone(), el.selected, el.enabled),
                },
                sheet: false,
                then: Box::new(ObservePurpose::Decide),
            },
        )
    }

    /// A look showed a sheet that is the owner's. What the look was for is kept for the look
    /// that shows the sheet gone, as after an unlock: an action whose result is not known yet is
    /// verified then; an approval is not carried across it but asked again; a plan is made
    /// again.
    pub(super) fn on_sheet(&mut self, now: u64, need: OwnerNeed, purpose: ObservePurpose) -> Out {
        let (app, place) = self.front.clone();
        let (then, unexpected) = match purpose {
            ObservePurpose::Owner(mut wait) => {
                wait.need = need;
                wait.sheet = true;
                return self.await_owner(now, wait);
            }
            ObservePurpose::Verify(mut pending) => {
                if let Some(SecretStep::Fill(s)) = &mut pending.secret {
                    s.sheet = true;
                }
                let asked = pending.owner_knows();
                (ObservePurpose::Verify(pending), !asked)
            }
            ObservePurpose::Focus(check) => (ObservePurpose::Focus(check), true),
            ObservePurpose::Reconsider(p) => (ObservePurpose::Reconsider(p), true),
            ObservePurpose::Approved(look) => match self.approval_interrupted(look.pending) {
                Resume::Reconsider(p) => (ObservePurpose::Reconsider(p), true),
                Resume::Decide | Resume::Owner(_) => (ObservePurpose::Decide, true),
            },
            ObservePurpose::Settle(settle) => {
                self.record_failure(&settle.pending, prompt::RESULT_RETURN_HELD);
                (ObservePurpose::Decide, true)
            }
            ObservePurpose::Decide | ObservePurpose::Vision | ObservePurpose::Replan(_) => (
                ObservePurpose::Decide,
                !std::mem::take(&mut self.sheet_expected),
            ),
        };
        let filling = matches!(&then, ObservePurpose::Verify(p)
            if matches!(p.secret, Some(SecretStep::Fill(_))));
        self.hand_back();
        self.start_wait(
            now,
            OwnerWait {
                need,
                base: need,
                app,
                place,
                unexpected,
                no_offer: false,
                warnings: String::new(),
                until: if filling {
                    Until::Filled
                } else {
                    Until::SheetGone
                },
                sheet: true,
                then: Box::new(then),
            },
        )
    }

    fn start_wait(&mut self, now: u64, wait: OwnerWait) -> Out {
        self.owners_turn = true;
        self.guarded = true;
        self.owner_wait_ms = 0;
        self.owner_last_ms = now;
        self.await_owner(now, Box::new(wait))
    }

    /// Emits `AwaitOwner`, or finishes `Interrupted` once the wait is too long.
    pub(super) fn await_owner(&mut self, now: u64, wait: Box<OwnerWait>) -> Out {
        let max = self.config.policy.max_owner_wait_ms;
        if self.owner_wait_ms >= max {
            let place =
                some(Some(wait.place.as_str())).map_or_else(String::new, |p| format!(" in {p}"));
            let summary = format!(
                "Stopped: Jarvis waited {} for you{place}, for {} (the limit is {}). Nothing went wrong with the task; run it again when you have the phone at hand.",
                minutes(self.owner_wait_ms),
                wait.need.what(),
                minutes(max)
            );
            self.private_end = true;
            return self.finish(now, OutcomeStatus::Interrupted, &summary);
        }
        let mut reason = wait.need.sentence(some(Some(wait.place.as_str())));
        if !wait.sheet {
            if wait.no_offer {
                reason.push_str(
                    " iOS shows nothing to fill in above the keyboard: check that this is the right place.",
                );
            }
            // Of the page, not of a sheet of the system's over it.
            reason.push_str(&wait.warnings);
        }
        if wait.unexpected {
            reason.push_str(
                " You were not asked about this before: close it if you do not expect it.",
            );
        }
        let (need, waited) = (wait.need, self.owner_wait_ms);
        let (app, place) = (wait.app.clone(), wait.place.clone());
        self.state = State::AwaitingOwner { wait };
        Out::await_owner(need, app, place, reason, waited)
    }

    /// The reply to `AwaitOwner`: the shell's timer fired (look), or a look of its own.
    pub(super) fn on_owner(
        &mut self,
        now: u64,
        wait: Box<OwnerWait>,
        event: Event,
        state: &str,
    ) -> Out {
        match event {
            Event::Tick => self.observe(Owed::OwnerWait, ObservePurpose::Owner(wait)),
            Event::ObserveFailed { .. } => self.await_owner(now, wait),
            Event::Observed(obs) => self.on_observation(
                now,
                ObservePurpose::Owner(wait),
                Event::Observed(obs),
                state,
            ),
            other => self.protocol_error(now, &other, state),
        }
    }

    /// A look during a wait, with the app that waits in front and no sheet over it.
    pub(super) fn owner_look(&mut self, now: u64, mut wait: Box<OwnerWait>) -> Out {
        let was_sheet = std::mem::take(&mut wait.sheet);
        let waited = self.owner_wait_ms;
        let mut offered = None;
        let over = match &mut wait.until {
            Until::SheetGone => true,
            Until::Filled => match wait.then.as_ref() {
                ObservePurpose::Verify(p) => match &p.secret {
                    Some(SecretStep::Fill(s)) => {
                        was_sheet
                            || self.filled_since(s)
                            || self.form_gone(s)
                            || waited >= FILL_WAIT_MS
                    }
                    _ => true,
                },
                _ => true,
            },
            Until::Changed { fingerprint, was } => self
                .current
                .screen
                .find_by_fingerprint(*fingerprint)
                .is_none_or(|e| (e.value.clone(), e.selected, e.enabled) != *was),
            Until::Typed { field, seen } => {
                let input = self.current.inputs.iter().find(|i| field.is_input(i));
                match input {
                    None => !self.shows_nothing(),
                    Some(i) => {
                        let mark = i.filled.map(u64::from).filter(|m| Some(*m) != field.mark);
                        let el = i
                            .fingerprint
                            .and_then(|f| self.current.screen.find_by_fingerprint(f));
                        let focused = el.is_some_and(|e| e.focused);
                        match mark {
                            None => {
                                *seen = None;
                                // iOS drew its suggestion after the look that found none.
                                if matches!(wait.base, OwnerNeed::Password | OwnerNeed::Code) {
                                    offered = el.filter(|e| e.focused).cloned();
                                }
                                false
                            }
                            Some(m) => {
                                let since = match seen {
                                    Some((s, since)) if *s == m => *since,
                                    _ => now,
                                };
                                *seen = Some((m, since));
                                // iOS filled it in (a sheet was up and is gone), the owner went
                                // on to another field, or they stopped typing.
                                was_sheet || !focused || now.saturating_sub(since) >= TYPING_REST_MS
                            }
                        }
                    }
                }
            }
        };
        if let Some(field) = offered.filter(|f| {
            matches!(self.pick(self.wanted(f).0), Some(Pick::One(i))
                if self.sign_in_step(&Action::Tap { element: i }).is_ok())
        }) {
            self.owner_wait_ms = 0;
            // The tap is a step of the task like any other.
            if let Some(stop) = self.budget_stop(now) {
                return stop;
            }
            return self.fill_in(now, &field, Source::Model);
        }
        if !over {
            wait.need = wait.base;
            return self.await_owner(now, wait);
        }
        self.owner_wait_ms = 0;
        self.owner_done(now, *wait, was_sheet)
    }

    /// The wait is over: what it was for goes on from this look.
    fn owner_done(&mut self, now: u64, wait: OwnerWait, was_sheet: bool) -> Out {
        let what = wait.base.what();
        match *wait.then {
            ObservePurpose::Verify(mut pending) => match pending.secret.take() {
                Some(SecretStep::Fill(mut s)) => {
                    s.sheet |= was_sheet;
                    s.waited = true;
                    self.after_fill(now, *pending, s)
                }
                secret => {
                    pending.secret = secret;
                    self.after_sheet(now, *pending, what)
                }
            },
            ObservePurpose::Focus(check) => self.after_focus_tap(now, *check),
            ObservePurpose::Reconsider(pending) => self.reconsider(now, *pending),
            _ => {
                self.replans = 0;
                let result = match wait.until {
                    // A sheet that came and went shows nothing.
                    Until::SheetGone => prompt::RESULT_SHEET_GONE,
                    // What the owner did themselves makes a step that failed before it history.
                    _ => {
                        self.evidence.worked(Weight::Moved);
                        self.budget.record_success();
                        prompt::RESULT_OWNER_DID_IT
                    }
                };
                self.history
                    .push(format!("waited for the owner: {what}"), result, false);
                self.decide(now)
            }
        }
    }

    /// An action after which a sheet of the owner's came up, once the sheet is gone: what
    /// changed is told; a screen that is as it was before means the owner closed the sheet, and
    /// the same control is not pressed again in this task.
    pub(super) fn after_sheet(
        &mut self,
        now: u64,
        mut pending: Pending,
        what: &'static str,
    ) -> Out {
        // A Return is judged by what it changed since the typing: the text alone is no sign
        // that the owner went through with anything.
        let base = if pending.stage == Stage::Return {
            &pending.bound
        } else {
            &pending.before
        };
        let changed = diff(base, &self.current.screen).changed;
        if !changed && !pending.settle_looked {
            pending.settle_looked = true;
            pending.sheet = Some(what);
            if let Some(out) = self.verify_settle(&pending) {
                return out;
            }
        }
        if changed {
            let change = describe_change(&pending.action, &pending.before_safe, &self.current.safe);
            let result = format!("ok; the owner dealt with {what}");
            self.record_success(&pending, &result, Some(change), String::new());
            return self.decide(now);
        }
        if let Some(e) = action_target(&pending.action, &pending.before) {
            let key = closed_key(&pending.action, e, &pending.before);
            self.closed_sheets.insert(key);
        }
        self.evidence.declined(what.to_owned(), Weight::Did);
        self.record_failure(&pending, &prompt::sheet_closed(what));
        self.decide(now)
    }
}

/// What a step whose sheet the owner closed is known by: the app, the control, and whether it
/// typed there (a field whose Return brought the sheet up can still be tapped).
fn closed_key(action: &Action, target: &Element, screen: &CompactScreen) -> (String, u64, bool) {
    (
        screen.app_bundle_id.trim().to_lowercase(),
        target.fingerprint,
        matches!(action, Action::Type { .. }),
    )
}

/// Longest name of a place or an entry in a question or a history line.
const MAX_WHAT_CHARS: usize = 100;

/// The name of an app or a site as the owner reads it in a question or a wait, on one line. A
/// host is not masked like other text of a screen: the owner judges by it, and a site can choose
/// one that the masking takes for a secret (`pin.evil.example`). One that is too long keeps its
/// start and its end: whose a site is stands at the end of its host. Review pass 41 (F4): as
/// every question names a place, an app's name that is not plain in quotes, and what a cut
/// leaves out is counted.
pub(super) fn place_text(name: &str) -> String {
    shown_place(name)
}
