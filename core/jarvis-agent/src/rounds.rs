//! Recognising a step when it comes again, and a task that goes round in circles.
//!
//! A task may take many steps, and the same ones many times: three albums are three trips
//! through the same menu, eight alarms are eight times "Delete". What tells it from a task that
//! is stuck is that something comes of it. A step that was carried out **went on** when
//!
//! * it was not taken before in this task: the same thing done to the same control, on a
//!   screen laid out like this one ([`same_layout`]);
//! * or a look since the step before it showed something the task had not been shown yet, the
//!   numbers in it aside ([`facts`]): a clock, a price or "Cart (4)" is not news by ticking;
//! * or it left less than it ever left before: a list that gets shorter;
//! * or it is a step that is there to be repeated ([`Step::again`]: a stepper, "Next", a key of
//!   a keypad, a scroll, a deletion) and it led to a screen not shown before.
//!
//! Any other step is a repetition. Repetitions in a row are a circle ([`Rounds::circle`]), of
//! one step ("Add to Cart" again and again) or of several (into the cart, back, into the cart,
//! back), whatever ticks on the screen meanwhile. The session warns about a circle twice, then
//! ends the task.
//!
//! A failed or declined step is neither: other rules count those. A wait and a look are not
//! steps here.

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use jarvis_proto::{Action, CompactScreen, Element, ParamKind, Role, ToolSpec};

/// What `action`, chosen on `screen`, does to which control: the same step gives the same
/// key whatever number its control has on another look (the control's fingerprint stands for
/// it). `None` when there is nothing to recognise it by, and for `done` and `fail`.
pub(crate) fn step_key(action: &Action, screen: &CompactScreen) -> Option<String> {
    let on = |i: u32| screen.get(i).map(|e| e.fingerprint);
    let name = action.name();
    Some(match action {
        Action::Tap { element } | Action::LongPress { element, .. } | Action::Clear { element } => {
            format!("{name}#{}", on(*element)?)
        }
        Action::Type {
            element,
            text,
            submit,
        } => {
            let field = match element {
                Some(i) => on(*i)?,
                None => {
                    screen
                        .elements
                        .iter()
                        .find(|e| e.focused && e.role.is_text_input())?
                        .fingerprint
                }
            };
            format!("{name}#{field}#{submit}#{text}")
        }
        Action::Scroll { direction, element } | Action::Swipe { direction, element } => {
            let at = match element {
                Some(i) => on(*i)?.to_string(),
                None => String::new(),
            };
            format!("{name}#{direction:?}#{at}")
        }
        Action::TapPoint { x, y } => format!("{name}#{x:.3}#{y:.3}"),
        Action::OpenApp { app } => format!("{name}#{}", app.trim().to_lowercase()),
        Action::OpenUrl { url } => format!("{name}#{}", url.trim()),
        Action::CallTool { name: tool, args } => format!("{name}#{tool}#{args}"),
        Action::AskUser { question } => {
            let words: Vec<&str> = question.split_whitespace().collect();
            format!("{name}#{}", words.join(" ").to_lowercase())
        }
        Action::PressHome | Action::Wait { .. } | Action::Look => name.to_owned(),
        Action::Done { .. } | Action::Fail { .. } => return None,
    })
}

/// A step as the circle rule knows it.
#[derive(Debug, Clone)]
pub(crate) struct Step {
    /// What it does to which control ([`step_key`]; of several controls that look the same,
    /// which one).
    key: String,
    /// The layout of the screen it was chosen on. `None` for a tool call and a question to
    /// the owner: those are the same wherever they are chosen.
    layout: Option<BTreeSet<u64>>,
    /// Repeating it is its use: that it led to a screen not shown before is enough.
    pub again: bool,
}

impl Step {
    /// `action` as chosen on `screen`. `None` for what is no step here: a wait, a look, the
    /// end of the task, and a tool call that hands over nothing but values of closed sets
    /// (`music_control` "next", said four times, is four songs).
    pub(crate) fn of(action: &Action, screen: &CompactScreen, tools: &[ToolSpec]) -> Option<Self> {
        let mut key = step_key(action, screen)?;
        let (on_screen, mut again) = match action {
            Action::Wait { .. } | Action::Look => return None,
            Action::CallTool { name, args } if only_chooses(name, args, tools) => return None,
            Action::CallTool { .. } | Action::AskUser { .. } => (false, false),
            Action::Scroll { .. } | Action::Swipe { .. } => (true, true),
            _ => (true, false),
        };
        if let Some(e) = action.element().and_then(|i| screen.get(i)) {
            // "Add" beside each of ten products: the third one is another step.
            let nth = screen
                .elements
                .iter()
                .take_while(|o| o.index != e.index)
                .filter(|o| o.fingerprint == e.fingerprint)
                .count();
            if nth > 0 {
                key.push_str(&format!("@{nth}"));
            }
            again |= is_adjuster(e);
        }
        Some(Self {
            key,
            layout: on_screen.then(|| layout(screen)),
            again,
        })
    }

    /// Whether `other` is the same step, chosen in the same place.
    fn is(&self, other: &Self) -> bool {
        self.key == other.key
            && match (&self.layout, &other.layout) {
                (Some(a), Some(b)) => same_layout(a, b),
                (None, None) => true,
                _ => false,
            }
    }
}

/// Labels of controls that step a value or a page; pressing them repeatedly is their use.
const ADJUSTER_LABELS: &[&str] = &[
    "+",
    "-",
    "\u{2212}",
    "plus",
    "minus",
    "increment",
    "decrement",
    "increase",
    "decrease",
    "add one",
    "remove one",
    "next",
    "previous",
    "next page",
    "previous page",
    "page down",
    "page up",
    "more",
    "show more",
    "load more",
    "see more",
    "zoom in",
    "zoom out",
    "volume up",
    "volume down",
    "undo",
    "redo",
    "forward",
    "rewind",
    "fast forward",
];

/// Beginnings of such labels: "Next Month", "Skip Forward 30 Seconds".
const ADJUSTER_STARTS: &[&str] = &[
    "next ",
    "previous ",
    "skip forward",
    "skip back",
    "forward ",
    "rewind ",
];

/// Sliders, pickers, the keys of a keypad and controls labelled like a stepper or pager.
fn is_adjuster(e: &Element) -> bool {
    if matches!(e.role, Role::Slider | Role::Picker) {
        return true;
    }
    let label = collapsed(&e.label).to_lowercase();
    let key = |c: char| c.is_ascii_digit() || matches!(c, '*' | '#');
    ADJUSTER_LABELS.contains(&label.as_str())
        || ADJUSTER_STARTS.iter().any(|s| label.starts_with(s))
        || (label.chars().count() == 1 && label.chars().all(key))
}

/// Whether a call hands its tool nothing but values of closed sets (`ParamKind::Choice`), at
/// least one.
fn only_chooses(name: &str, args: &serde_json::Value, tools: &[ToolSpec]) -> bool {
    let Some(spec) = tools.iter().find(|t| t.name == name) else {
        return false;
    };
    let given = args.as_object().filter(|m| !m.is_empty());
    given.is_some_and(|m| {
        m.keys().all(|key| {
            let param = spec.params.iter().find(|p| p.name == *key);
            param.is_some_and(|p| matches!(p.kind, ParamKind::Choice(_)))
        })
    })
}

/// Two screens share a layout when at least this share of the smaller one's element
/// fingerprints is in the other (a counter or a typed value changing keeps the layout; a
/// new page of a wizard does not).
const SAME_LAYOUT: f64 = 0.75;

fn layout(screen: &CompactScreen) -> BTreeSet<u64> {
    screen.elements.iter().map(|e| e.fingerprint).collect()
}

/// Whether two element sets share a layout (see [`SAME_LAYOUT`]).
pub(crate) fn same_layout(a: &BTreeSet<u64>, b: &BTreeSet<u64>) -> bool {
    let smaller = a.len().min(b.len());
    if smaller == 0 {
        return a.is_empty() && b.is_empty();
    }
    let shared = a.intersection(b).count();
    // Element counts are far below 2^52, so the conversions are exact.
    #[allow(clippy::cast_precision_loss)]
    let share = shared as f64 / smaller as f64;
    share >= SAME_LAYOUT
}

/// A step that was carried out.
#[derive(Clone)]
struct Taken {
    step: Step,
    /// As described to the model.
    what: String,
    /// The prompt-safe screen it was chosen on, as long as a note can ask for it
    /// ([`Rounds::forget`]).
    before: Option<Arc<CompactScreen>>,
    /// What the screen after it showed, and how often ([`facts`]).
    left: BTreeMap<u64, u32>,
    /// It was taken before, and nothing came of it this time.
    repeats: bool,
}

/// The steps of a task and what it has been shown. No `Debug`: the texts quote screen labels.
#[derive(Clone, Default)]
pub(crate) struct Rounds {
    /// Everything the screens showed ([`facts`]).
    seen: BTreeSet<u64>,
    /// Every screen shown, exactly (`jarvis_observe::screen_hash`).
    screens: BTreeSet<u64>,
    /// Since the last step: something new was shown, and a screen that is new as a whole.
    news: bool,
    new_screen: bool,
    /// The steps carried out, oldest first.
    steps: Vec<Taken>,
    /// How often the model was warned of the circle it is in.
    warnings: u32,
}

/// A circle the task is in.
pub(crate) struct Circle<'a> {
    /// Its steps, as described to the model.
    pub steps: Vec<&'a str>,
    /// How often they were taken in a row.
    pub times: usize,
    /// The prompt-safe screen the first of them was chosen on (in a round of more than
    /// [`KEPT_SCREENS`] steps the oldest one still kept).
    pub since: &'a CompactScreen,
}

/// How many screens from before the first repetition are kept, to say what changed since the
/// first round. A screen can have thousands of elements and a task takes dozens of steps;
/// rounds of more than a few steps are rare.
const KEPT_SCREENS: usize = 8;

impl Rounds {
    /// A look at the phone (`hash`: its `screen_hash`).
    pub(crate) fn saw(&mut self, screen: &CompactScreen, hash: u64) {
        for fact in facts(screen) {
            self.news |= self.seen.insert(fact);
        }
        self.new_screen |= self.screens.insert(hash);
    }

    /// Whether `step` was taken before in this task.
    pub(crate) fn knows(&self, step: &Step) -> bool {
        self.steps.iter().any(|t| t.step.is(step))
    }

    /// `step` was carried out and left the screen `after`: whether the task went on with it.
    pub(crate) fn took(
        &mut self,
        step: Step,
        what: String,
        before: Arc<CompactScreen>,
        after: &CompactScreen,
    ) -> bool {
        let mut left = BTreeMap::new();
        for fact in facts(after) {
            let n: &mut u32 = left.entry(fact).or_default();
            *n = n.saturating_add(1);
        }
        let mut earlier = self.steps.iter().filter(|t| t.step.is(&step)).peekable();
        let went_on = earlier.peek().is_none()
            || self.news
            || (step.again && self.new_screen)
            || earlier.all(|t| fewer(&left, &t.left));
        self.news = false;
        self.new_screen = false;
        if went_on {
            self.warnings = 0;
        }
        self.steps.push(Taken {
            step,
            what,
            before: Some(before),
            left,
            repeats: !went_on,
        });
        self.forget();
        went_on
    }

    /// Lets go of the screens no circle can begin with any more. It begins with the first of
    /// the repetitions at the end, or up to one round before them ([`Self::last_circle`]).
    fn forget(&mut self) {
        let first = self.steps.len().saturating_sub(self.repetitions());
        let oldest = first.saturating_sub(KEPT_SCREENS);
        for (i, taken) in self.steps.iter_mut().enumerate() {
            if !(oldest..=first).contains(&i) {
                taken.before = None;
            }
        }
    }

    /// How many repetitions there are at the end, in a row.
    fn repetitions(&self) -> usize {
        self.steps.iter().rev().take_while(|t| t.repeats).count()
    }

    /// The circle the last steps are in, if they are repetitions.
    pub(crate) fn circle(&self) -> Option<Circle<'_>> {
        let circle = self.last_circle();
        let distinct = keys(circle);
        let since = circle.iter().find_map(|t| t.before.as_deref())?;
        // Each of them once, as they came in the last round.
        let mut last = BTreeSet::new();
        let mut steps: Vec<&str> = circle
            .iter()
            .rev()
            .filter(|t| last.insert(t.step.key.as_str()))
            .map(|t| t.what.as_str())
            .collect();
        steps.reverse();
        Some(Circle {
            steps,
            times: circle.len().checked_div(distinct.len())?,
            since,
        })
    }

    /// The repetitions at the end, and the round before them: that one was still new when it
    /// was taken.
    fn last_circle(&self) -> &[Taken] {
        let (before, repeated) = self
            .steps
            .split_at(self.steps.len().saturating_sub(self.repetitions()));
        let round = keys(repeated);
        let first = before
            .iter()
            .rev()
            .take(round.len())
            .take_while(|t| round.contains(t.step.key.as_str()))
            .count();
        self.steps
            .get(before.len().saturating_sub(first)..)
            .unwrap_or_default()
    }

    /// Whether `step` would begin another round of the circle the task is in.
    pub(crate) fn again(&self, step: &Step) -> bool {
        self.last_circle().iter().any(|t| t.step.is(step))
    }

    /// Warnings given about this circle.
    pub(crate) fn warnings(&self) -> u32 {
        self.warnings
    }

    /// One more warning was given.
    pub(crate) fn warned(&mut self) {
        self.warnings = self.warnings.saturating_add(1);
    }
}

/// The different steps among `taken`.
fn keys(taken: &[Taken]) -> BTreeSet<&str> {
    taken.iter().map(|t| t.step.key.as_str()).collect()
}

/// Whether `a` holds less than `b`, and nothing that `b` does not hold.
fn fewer(a: &BTreeMap<u64, u32>, b: &BTreeMap<u64, u32>) -> bool {
    a != b && a.iter().all(|(k, n)| b.get(k).is_some_and(|m| n <= m))
}

/// What a screen shows, one entry for every element: its role, its label, value and state,
/// without the numbers. What a text input holds is left out: that is mostly what Jarvis typed
/// itself.
fn facts(screen: &CompactScreen) -> impl Iterator<Item = u64> + '_ {
    screen.elements.iter().map(|e| {
        let mut h = DefaultHasher::new();
        e.role.as_str().hash(&mut h);
        without_numbers(&e.label).hash(&mut h);
        if !e.role.is_text_input() {
            e.value.as_deref().map(without_numbers).hash(&mut h);
        }
        (e.enabled, e.selected).hash(&mut h);
        h.finish()
    })
}

/// `text` with every number in it as "#". How far something has come stays: "3 of 10", "3/10"
/// (a small number, a short word or a slash, a number that is not smaller).
fn without_numbers(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let number = |w: Option<&&str>| -> Option<u64> {
        w.filter(|w| w.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|w| w.parse().ok())
    };
    // The longest word between the two: "of", "von", "sur".
    const LINK: usize = 3;
    let far = |at: usize, total: usize| matches!((number(words.get(at)), number(words.get(total))), (Some(a), Some(b)) if a <= b);
    let mut out = String::with_capacity(text.len());
    for (i, w) in words.iter().enumerate() {
        let link = |j: usize| words.get(j).is_some_and(|w| w.chars().count() <= LINK);
        let progress = (link(i + 1) && far(i, i + 2))
            || (i >= 2 && link(i - 1) && far(i - 2, i))
            || w.split_once('/').is_some_and(
                |(a, b)| matches!((number(Some(&a)), number(Some(&b))), (Some(a), Some(b)) if a <= b),
            );
        if !out.is_empty() {
            out.push(' ');
        }
        if progress {
            out.push_str(w);
        } else {
            mask(w, &mut out);
        }
    }
    out
}

/// `word` with its digits, and what stands between them ("1,234.50", "9:41"), as one "#".
fn mask(word: &str, out: &mut String) {
    let mut chars = word.chars().peekable();
    while let Some(c) = chars.next() {
        if !c.is_ascii_digit() {
            out.push(c);
            continue;
        }
        out.push('#');
        while let Some(&n) = chars.peek() {
            let mut ahead = chars.clone();
            ahead.next();
            let inner = matches!(n, '.' | ',' | ':' | '\'' | '-' | '/')
                && ahead.peek().is_some_and(char::is_ascii_digit);
            if !(n.is_ascii_digit() || inner) {
                break;
            }
            chars.next();
        }
    }
}

/// Whitespace runs as one space, trimmed.
fn collapsed(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The most times a request can ask for the same thing ([`asked_times`]).
const MAX_ASKED: usize = 20;

/// How often the owner may have asked for one thing: the largest whole number in the request
/// ("add 8 cans", "blink the light ten times"), up to [`MAX_ASKED`], 0 without one. A round that
/// comes that often is what they want, though nothing but a number changes on the screen. Times
/// of day, dates, prices and decimals are no such number; "at 8" cannot be told from "8 cans",
/// which only makes the last warning come later.
pub(crate) fn asked_times(request: &str) -> usize {
    const WORDS: [(&str, usize); 16] = [
        ("twice", 2),
        ("two", 2),
        ("thrice", 3),
        ("three", 3),
        ("four", 4),
        ("five", 5),
        ("six", 6),
        ("seven", 7),
        ("eight", 8),
        ("nine", 9),
        ("ten", 10),
        ("eleven", 11),
        ("twelve", 12),
        ("dozen", 12),
        ("fifteen", 15),
        ("twenty", 20),
    ];
    request
        .split_whitespace()
        .filter_map(|w| {
            let w = w
                .trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase();
            let word = WORDS.iter().find(|(name, _)| *name == w).map(|(_, n)| *n);
            word.or_else(|| w.parse().ok())
        })
        .filter(|n| *n <= MAX_ASKED)
        .max()
        .unwrap_or(0)
}

/// How often an action was chosen on one exact screen, and whether anything ever came of it.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Tries {
    /// Times it was chosen since the task last went on (when it works) or in all.
    pub times: u32,
    /// It changed the screen at least once: coming here again is a circle, not a dead button.
    pub worked: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use jarvis_observe::{compact, screen_hash};
    use jarvis_proto::fixtures::{node, rect, screen, text, IPHONE_SIZE};
    use jarvis_proto::UiNode;

    /// A page of `app` with these texts and buttons.
    fn page(app: &str, texts: &[&str], buttons: &[&str]) -> CompactScreen {
        let mut y = 100.0;
        let mut kids = Vec::new();
        for t in texts {
            kids.push(text(t, rect(16.0, y, 300.0, 30.0)));
            y += 40.0;
        }
        for b in buttons {
            kids.push(node(Role::Button, b, rect(16.0, y, 300.0, 40.0)));
            y += 50.0;
        }
        compact(&screen(
            app,
            "App",
            UiNode::new(Role::Application, IPHONE_SIZE.to_rect()).with_children(kids),
            false,
        ))
    }

    /// The `nth` control labelled `label`.
    fn tap(on: &CompactScreen, label: &str, nth: usize) -> Action {
        let mut found = on.elements.iter().filter(|e| e.label == label);
        Action::Tap {
            element: found.nth(nth).expect(label).index,
        }
    }

    /// Takes `action` on `from`, which leads to `to`; whether the task went on.
    fn go(r: &mut Rounds, from: &CompactScreen, action: &Action, to: &CompactScreen) -> bool {
        r.saw(from, screen_hash(from));
        let step = Step::of(action, from, &[]).expect("a step");
        let what = format!("{action:?}");
        r.saw(to, screen_hash(to));
        r.took(step, what, Arc::new(from.clone()), to)
    }

    fn times(r: &Rounds) -> usize {
        r.circle().map_or(0, |c| c.times)
    }

    #[test]
    fn numbers_are_no_news_but_how_far_something_has_come_is() {
        for (text, plain) in [
            ("Cart (3)", "Cart (#)"),
            ("9:41", "#"),
            ("$1,234.50 today", "$# today"),
            ("-12 °C", "-# °C"),
            ("Question 3 of 10", "Question 3 of 10"),
            ("Seite 2 von 5", "Seite 2 von 5"),
            ("3/10", "3/10"),
            ("10 of 3", "# of #"),
            ("5 minutes 30", "# minutes #"),
            ("no numbers", "no numbers"),
            ("", ""),
        ] {
            assert_eq!(without_numbers(text), plain, "{text}");
        }
    }

    #[test]
    fn a_request_can_ask_for_many_times() {
        for (request, times) in [
            ("Add 8 cans of soup to the cart", 8),
            ("Blink the light ten times, please", 10),
            ("Order 2 pizzas for 12", 12),
            ("Transfer 250 euros", 0),
            ("Wake me at 7:30", 0),
            ("Pay $14.50", 0),
            ("Turn off Wi-Fi", 0),
        ] {
            assert_eq!(asked_times(request), times, "{request}");
        }
    }

    #[test]
    fn two_steps_round_and_round_are_a_circle_whatever_ticks() {
        let mut r = Rounds::default();
        let shop = |n: u32| {
            page(
                "shop",
                &["Headphones", "Wireless, black", &format!("Cart ({n})")],
                &["Add to Cart", "Back"],
            )
        };
        let list = |n: u32| {
            page(
                "shop",
                &["Products", "Headphones", &format!("Cart ({n})")],
                &["Open", "Filter"],
            )
        };
        assert!(go(
            &mut r,
            &shop(0),
            &tap(&shop(0), "Add to Cart", 0),
            &shop(1)
        ));
        assert!(go(&mut r, &shop(1), &tap(&shop(1), "Back", 0), &list(1)));
        assert!(go(&mut r, &list(1), &tap(&list(1), "Open", 0), &shop(1)));
        assert_eq!(times(&r), 0);
        for n in 1..=4 {
            let steps = [
                (shop(n), "Add to Cart", shop(n + 1)),
                (shop(n + 1), "Back", list(n + 1)),
                (list(n + 1), "Open", shop(n + 1)),
            ];
            for (from, label, to) in &steps {
                assert!(!go(&mut r, from, &tap(from, label, 0), to), "{n} {label}");
            }
            assert_eq!(times(&r), n as usize + 1);
        }
        let circle = r.circle().unwrap();
        assert_eq!(circle.steps.len(), 3);
        assert!(circle.since.elements.iter().any(|e| e.label == "Cart (0)"));
        // One of them again would be another round, anything else would not.
        let step = |s: &CompactScreen, label| Step::of(&tap(s, label, 0), s, &[]).unwrap();
        assert!(r.again(&step(&shop(5), "Add to Cart")));
        assert!(!r.again(&step(&list(5), "Filter")));
    }

    /// A long task holds on to a handful of screens, not to all of them. A round of more steps
    /// than that is described from the oldest screen that is left.
    #[test]
    fn only_screens_a_circle_can_begin_with_are_kept() {
        let kept = |r: &Rounds| r.steps.iter().filter(|t| t.before.is_some()).count();
        let buttons = ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L"];
        let menu = |n: usize| page("app", &["Menu", &format!("Points {n}")], &buttons);
        let mut r = Rounds::default();
        for (n, label) in buttons.iter().cycle().take(4 * buttons.len()).enumerate() {
            go(&mut r, &menu(n), &tap(&menu(n), label, 0), &menu(n + 1));
            assert!(kept(&r) <= KEPT_SCREENS + 1, "{n}");
        }
        let circle = r.circle().unwrap();
        assert_eq!((circle.steps.len(), circle.times), (buttons.len(), 4));
        let oldest = format!("Points {}", buttons.len() - KEPT_SCREENS);
        assert!(circle.since.elements.iter().any(|e| e.label == oldest));
    }

    #[test]
    fn something_new_ends_a_circle() {
        let mut r = Rounds::default();
        let a = page("app", &["One", "Two", "Three"], &["Go"]);
        let b = page("app", &["Four", "Five", "Six"], &["Back"]);
        for _ in 0..3 {
            go(&mut r, &a, &tap(&a, "Go", 0), &b);
            go(&mut r, &b, &tap(&b, "Back", 0), &a);
        }
        assert_eq!(times(&r), 3);
        r.warned();
        let answer = page("app", &["Four", "Five", "Six", "Mom wrote back"], &["Back"]);
        assert!(go(&mut r, &a, &tap(&a, "Go", 0), &answer));
        assert_eq!((times(&r), r.warnings()), (0, 0));
    }

    /// The same button for every row: a list that gets shorter goes on, and so does a
    /// deletion that lets another row move up; a button that does nothing useful does not.
    #[test]
    fn a_list_that_gets_shorter_is_no_circle() {
        let mut r = Rounds::default();
        let alarms = |n: usize| {
            let rows = vec!["Alarm, 7:00"; n];
            page("clock", &rows, &["Remove", "Sort", "Done"])
        };
        for n in (1..=8).rev() {
            let (from, to) = (alarms(n), alarms(n - 1));
            assert!(go(&mut r, &from, &tap(&from, "Remove", 0), &to), "{n}");
        }
        let same = alarms(3);
        for n in 0..4 {
            assert_eq!(go(&mut r, &same, &tap(&same, "Sort", 0), &same), n == 0);
        }
        assert_eq!(times(&r), 4);
    }

    #[test]
    fn steppers_and_scrolls_go_on_as_long_as_the_screen_is_new() {
        let mut r = Rounds::default();
        let guests = |n: u32| page("rides", &["Guests", &n.to_string(), "Total"], &["+", "OK"]);
        for n in 1..=8 {
            let (from, to) = (guests(n), guests(n + 1));
            assert!(go(&mut r, &from, &tap(&from, "+", 0), &to), "{n}");
        }
        // A carousel that begins again from its first page shows nothing new.
        let ad = |n: u32| {
            page(
                "shop",
                &["Offers", &format!("Offer {}", n % 3)],
                &["Next", "A", "B", "C", "D"],
            )
        };
        let went_on: Vec<bool> = (0..6)
            .map(|n| go(&mut r, &ad(n), &tap(&ad(n), "Next", 0), &ad(n + 1)))
            .collect();
        assert_eq!(went_on, [true, true, false, false, false, false]);
    }

    /// "Add" beside three products is three steps; a second time through them is a circle.
    #[test]
    fn controls_that_look_the_same_are_told_apart_by_their_place() {
        let mut r = Rounds::default();
        let s = page("shop", &["Milk", "Bread", "Jam"], &["Add", "Add", "Add"]);
        let took = |r: &mut Rounds| -> Vec<bool> {
            (0..3).map(|n| go(r, &s, &tap(&s, "Add", n), &s)).collect()
        };
        assert_eq!(took(&mut r), [true; 3]);
        assert_eq!(took(&mut r), [false; 3]);
        assert_eq!(times(&r), 2);
    }

    #[test]
    fn a_question_is_the_same_on_every_screen_and_a_wait_is_no_step() {
        let mut r = Rounds::default();
        let ask = Action::AskUser {
            question: "Which  one?".into(),
        };
        for n in 0..3 {
            let s = page("app", &[&"x".repeat(n + 1)], &[]);
            r.saw(&s, screen_hash(&s));
            r.news = false;
            let step = Step::of(&ask, &s, &[]).unwrap();
            assert_eq!(r.took(step, "ask".into(), Arc::new(s.clone()), &s), n == 0);
        }
        let s = page("app", &["x"], &[]);
        assert!(Step::of(&Action::Wait { ms: 1000 }, &s, &[]).is_none());
        assert!(Step::of(&Action::Look, &s, &[]).is_none());
    }
}
