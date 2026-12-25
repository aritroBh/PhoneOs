//! The app that happens to be open when a task begins.
//!
//! A spoken task begins behind whatever the owner had open, and need not mean it
//! (`SessionConfig::front_app_by_chance`). An app on the deny list would end it there, although
//! nobody asked for anything in that app. So it is left for the Home Screen first, once: the
//! look that showed it is dropped, nothing of it is in a prompt, a history line or on a paired
//! device, and the model is told that something was open.
//!
//! The words come first ([`is_about`]): a task about what is on the screen, or one that names
//! the app, means it, and then the app ends the task. So does a denied app that is met later.

use jarvis_memory::words::tokens;
use jarvis_proto::{Event, Key, RunnerCommand, Screen};
use jarvis_safety::{check_app, is_springboard, FlowContext};

use super::{LockSignal, Out, Session, MAX_LOCK_REFUSALS};
use crate::prompt;
use crate::state::{ObservePurpose, Owed, State};

/// What is known of the app that was open when the task began.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) enum OpenBefore {
    /// No look has shown it yet (at most an alert that lay over it).
    #[default]
    Unseen,
    /// It is on the deny list, and the Home Screen was asked for.
    Left,
    /// Something else was in front since, or the task means it.
    Past,
}

/// Why nothing of the last look is shown to the model or to a paired device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Withheld {
    /// Jarvis's own page, and the run does not drive it.
    OwnPage,
    /// An app on the deny list. The look was dropped.
    Denied,
}

/// Words that point at something in front of the speaker.
const POINTING: &[&str] = &[
    "this",
    "these",
    "those",
    "here",
    // German, French, Spanish, Italian, Portuguese, Dutch.
    "dies",
    "diese",
    "diesem",
    "diesen",
    "dieser",
    "dieses",
    "hier",
    "ceci",
    "cela",
    "\u{e7}a",
    "cette",
    "cet",
    "ces",
    "ici",
    "esto",
    "este",
    "esta",
    "estos",
    "estas",
    "aqu\u{ed}",
    "aqui",
    "questo",
    "questa",
    "questi",
    "queste",
    "qui",
    "isto",
    "isso",
    "dit",
    "deze",
];

/// Behind a pointing word these make a time of it ("this weekend").
const TIMES: &[&str] = &[
    "time",
    "moment",
    "minute",
    "hour",
    "day",
    "days",
    "week",
    "weekend",
    "month",
    "year",
    "morning",
    "noon",
    "afternoon",
    "evening",
    "night",
    "coming",
    "past",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
    "spring",
    "summer",
    "autumn",
    "fall",
    "winter",
    "woche",
    "wochenende",
    "monat",
    "jahr",
    "morgen",
    "nachmittag",
    "abend",
    "nacht",
    "mal",
    "semaine",
    "ann\u{e9}e",
    "nuit",
    "fois",
    "semana",
    "mes",
    "a\u{f1}o",
    "ma\u{f1}ana",
    "tarde",
    "noche",
    "vez",
    "fin",
    "settimana",
    "mese",
    "anno",
    "mattina",
    "pomeriggio",
    "sera",
    "notte",
    "volta",
    "m\u{ea}s",
    "ano",
    "manh\u{e3}",
    "noite",
    "fim",
    "maand",
    "jaar",
    "ochtend",
    "middag",
    "avond",
    "keer",
];

/// In front of "here" these make a place on the map of it ("a restaurant near here").
const AROUND: &[&str] = &["near", "around", "from", "to", "of"];

/// What only a screen has, and what is only done on one.
const ON_SCREENS: &[&str] = &[
    "screen",
    "onscreen",
    "page",
    "scroll",
    "swipe",
    "tap",
    "click",
    "zoom",
    "refresh",
    "reload",
    "bildschirm",
    "\u{e9}cran",
    "pantalla",
    "schermo",
    "ecr\u{e3}",
    "tela",
    "scherm",
];

/// Whether `text` is about what is on the screen: it points at it ("reply to this"), says what
/// is done with a screen ("scroll down"), or names the app in front (`names`).
///
/// It looks at single words, not at sentences. A word too many ends the task at an app on the
/// deny list, one too few sends the model looking for what the task means: it knows that
/// something was open.
fn is_about(text: &str, names: &[&str]) -> bool {
    let words = tokens(text);
    let is = |at: Option<usize>, list: &[&str]| {
        at.and_then(|i| words.get(i))
            .is_some_and(|w| list.contains(&w.as_str()))
    };
    let points = |(i, word): (usize, &String)| match word.as_str() {
        // It joins two sentences as well ("tell Anna that I'm late").
        "that" => i + 1 == words.len(),
        "here" if is(i.checked_sub(1), AROUND) => false,
        w if POINTING.contains(&w) => !is(Some(i + 1), TIMES),
        w => ON_SCREENS.contains(&w),
    };
    let named = |name: &&str| {
        let name = tokens(name);
        !name.is_empty() && words.windows(name.len()).any(|w| *w == name)
    };
    words.iter().enumerate().any(points) || names.iter().any(named)
}

impl Session {
    /// Whether the app on `screen` is the one that happened to be open when the task began, and
    /// the task is not about it. Jarvis's own app and the Home Screen are none, and a sheet only
    /// the owner may answer has to be answered first.
    fn happens_to_be_open(&self, screen: &Screen) -> bool {
        let app = screen.app_bundle_id.as_str();
        self.config.front_app_by_chance
            && self.open_before == OpenBefore::Unseen
            && !is_springboard(app)
            && !self.is_agent_app(app)
            && Self::sheet_on(screen).is_none()
            && !self.means(screen)
    }

    /// Whether the task means the app on `screen`: its words are about it, or a routine learned
    /// for these words begins inside that app.
    fn means(&self, screen: &Screen) -> bool {
        let app = screen.app_bundle_id.as_str();
        let step = self.replay.as_ref().and_then(|r| r.current_step());
        if step.is_some_and(|s| s.action.acts_on_screen() && s.app_bundle_id == app) {
            return true;
        }
        let listed = self.apps.iter().map(|a| (&a.bundle_id, &a.name));
        let catalog = self.config.catalog.iter();
        let known = catalog
            .clone()
            .map(|a| (&a.bundle_id, &a.name))
            .chain(listed)
            .filter(|(id, _)| id.eq_ignore_ascii_case(app))
            .map(|(_, name)| name);
        let aliases = catalog
            .filter(|a| a.bundle_id.eq_ignore_ascii_case(app))
            .flat_map(|a| &a.aliases);
        let names = screen.app_name.iter().chain(known).chain(aliases);
        let names: Vec<&str> = names.map(String::as_str).collect();
        is_about(&self.task.text, &names)
    }

    /// Leaves an app on the deny list that happens to be open: the Home Screen first, and the
    /// look that showed it is dropped. `None` when the look is to be taken in.
    pub(super) fn leave_unread(
        &mut self,
        purpose: &ObservePurpose,
        screen: &Screen,
    ) -> Option<Out> {
        let denied = check_app(&self.config.policy, &screen.app_bundle_id).is_denied();
        if !denied || *purpose != ObservePurpose::Decide || !self.happens_to_be_open(screen) {
            return None;
        }
        self.open_before = OpenBefore::Left;
        self.withheld = Some(Withheld::Denied);
        // Once, also when a lock sends Jarvis home twice.
        if !self.notes.iter().any(|n| n == prompt::LEFT_UNREAD_NOTE) {
            self.notes.push(prompt::LEFT_UNREAD_NOTE.to_owned());
        }
        self.state = State::AwaitingHome;
        let home = RunnerCommand::PressKey {
            key: Key::Home,
            expect: None,
        };
        Some(self.emit(home, None))
    }

    /// The runner's reply to that press: look, whatever it says. The phone locked: the same
    /// again after the unlock.
    pub(super) fn on_home(&mut self, now: u64, event: Event, state: &str) -> Out {
        let Event::ActResult(result) = event else {
            return self.protocol_error(now, &event, state);
        };
        if result.is_device_locked() {
            return self.interrupt(now, State::AwaitingHome, LockSignal::Reply, false);
        }
        if result.ok {
            self.lock_refusals = 0;
        }
        self.observe(Owed::AfterCommand, ObservePurpose::Decide)
    }

    /// The phone locked while Home was being pressed: that app may still be in front after the
    /// unlock, and is left then. Not again and again: a lock may be what follows each time.
    pub(super) fn home_interrupted(&mut self) {
        self.lock_refusals = self.lock_refusals.saturating_add(1);
        if self.lock_refusals <= MAX_LOCK_REFUSALS {
            self.open_before = OpenBefore::Unseen;
        }
    }

    /// Whether the look at `screen` (whose place is known already) is shown to nobody, and why.
    pub(super) fn withhold(&mut self, screen: &Screen) -> Option<Withheld> {
        let app = &screen.app_bundle_id;
        if self.is_agent_app(app) && !self.config.drive_own_app {
            self.open_before = OpenBefore::Past;
            return Some(Withheld::OwnPage);
        }
        // An alert or a sheet of iOS lies over the app, which is still the one it was.
        if self.here != FlowContext::SystemAlert && self.sheet.is_none() {
            self.open_before = OpenBefore::Past;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_task_about_the_screen_is_told_from_one_that_only_uses_its_words() {
        for (text, about) in [
            ("Reply to this", true),
            ("reply to this, please", true),
            ("This is wrong, fix it", true),
            ("Buy these", true),
            ("What does that mean? Translate that", true),
            ("What does it say here", true),
            ("Tap Send", true),
            ("Traduce esto", true),
            ("Rispondi a questo", true),
            ("Antwoord op deze", true),
            // The word means a time, a place on the map, or nothing at all.
            ("Wake me up this Friday", false),
            ("What's on this weekend", false),
            ("Wake me at seven these days", false),
            ("How do I get from here to the station", false),
            ("Remind me that the milk is out", false),
            ("Que pasa esta noche", false),
            ("Cosa faccio questa sera", false),
            ("Order a pizza", false),
            ("", false),
        ] {
            assert_eq!(is_about(text, &["Messages"]), about, "{text}");
        }
    }

    #[test]
    fn a_task_that_names_the_open_app_is_about_it() {
        for (text, names, about) in [
            ("Check my messages", &["Messages"][..], true),
            ("Text Anna in WhatsApp", &["WhatsApp"], true),
            ("Navigate home with google maps", &["Google Maps"], true),
            ("Open Maps", &["Google Maps"], false),
            ("Send a message", &["Messages"], false),
            ("Check the weather", &[""], false),
            ("Check the weather", &["Climate", "Weather"], true),
        ] {
            assert_eq!(is_about(text, names), about, "{text} {names:?}");
        }
    }
}
