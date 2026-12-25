//! Learned routines, as one property: **a task done with what earlier runs taught does what
//! the model alone would have done, or nothing.**
//!
//! A small phone with one app (messages, settings, notes, a shop, facts, lists) is drawn from
//! a state. The owner asks for things in their own words, one after another; between two
//! tasks the phone changes as phones do (other previews and times, another order, new
//! messages, the app closed or left where it was), and now and then in a way that makes the
//! old steps wrong (a second Sam, a switch that is on already, text left in a field, an alert
//! in front, a button that is gone, a message that is not delivered, a page still loading).
//! On some phones the app is a website in the browser, and now and then another site is open
//! that looks the same.
//!
//! The model is an oracle: it knows the state and the request, and always chooses the next
//! right step. Every task is done twice from the same state: by the oracle alone, and with
//! the memory of all tasks before. Checked for each:
//!
//! 1. the same deeds in the same order (messages sent, switches pressed, things added,
//!    bought and deleted), whatever the routine did and wherever it stopped;
//! 2. the same result; "Done (saved routine)" only when the task is done, and never for a
//!    question, whose answer is the one on the phone now;
//! 3. every deed the oracle's run was asked about is asked about (in a browser: every
//!    message, purchase and deletion), and with a "no" nothing is done;
//! 4. no more model calls than without the memory, and none for an ordinary task that was
//!    done before in the same way;
//! 5. nothing that only a screen said is in the stored routines, and nothing that a screen
//!    of an earlier task said is in a prompt.
//!
//! Seeded (xorshift); a failure names its seed (`ROUTINE_SEED=<seed>` runs it alone and
//! prints every task); `ROUTINE_PHONES=<n>` changes how many phones are tried, and
//! `ROUTINE_FIRST=<seed>` where to begin.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::cast_precision_loss
)]

mod common;

use std::collections::BTreeMap;
use std::fmt::Write as _;

use common::*;
use jarvis_agent::Session;
use jarvis_memory::MemoryStore;
use jarvis_proto::fixtures::{node, rect, screen, text, IPHONE_SIZE};
use jarvis_proto::{
    Answerer, Effect, Event, Key, ModelOutput, Observation, OutcomeStatus, Point, Rect,
    RiskCategory, Role, RunnerCommand, RunnerResult, Screen, SessionConfig, TaskSpec, TimedEvent,
    UiNode,
};

const DEFAULT_PHONES: u64 = 400;
/// Tasks done one after another on each phone.
const TASKS: usize = 7;

struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Rng {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    fn chance(&mut self, pct: usize) -> bool {
        self.below(100) < pct
    }
    fn pick<T: Clone>(&mut self, all: &[T]) -> T {
        all[self.below(all.len())].clone()
    }
    fn shuffle<T>(&mut self, all: &mut [T]) {
        for i in (1..all.len()).rev() {
            all.swap(i, self.below(i + 1));
        }
    }
    /// A word that stands nowhere else: what only a screen says.
    fn mark(&mut self) -> String {
        let mut w = String::from("zq");
        for _ in 0..5 {
            w.push(char::from(b'a' + self.below(26) as u8));
        }
        w
    }
}

// ---- the phone ----------------------------------------------------------------------------------

const DEN: &str = "com.example.den";
const SAFARI: &str = "com.apple.mobilesafari";

#[derive(Clone, Debug, PartialEq)]
enum Page {
    Home,
    Start,
    People,
    Chat(String),
    Settings,
    Switch(String),
    Notes,
    Note(String),
    Shop,
    Product(String),
    Thanks,
    Facts,
    Fact(String),
    Lists,
    List(String),
}

#[derive(Clone, Debug, PartialEq)]
enum Deed {
    Sent { to: String, text: String },
    Pressed { switch: String, on: bool },
    Added { product: String },
    Bought { product: String },
    Deleted { note: String },
    Listed { list: String, item: String },
}

impl Deed {
    /// Nobody can take it back.
    fn is_grave(&self) -> bool {
        matches!(
            self,
            Deed::Sent { .. } | Deed::Bought { .. } | Deed::Deleted { .. }
        )
    }
}

/// What is in front of the page.
#[derive(Clone, Debug, PartialEq)]
enum Front {
    /// Has to be dismissed, whatever the task is.
    News(String),
    /// "Delete note?"
    Delete(String),
}

/// What goes wrong at the last step.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fault {
    /// It is not done, and the page says so.
    Refused,
    /// The button is there and cannot be pressed.
    Disabled,
}

#[derive(Clone)]
struct World {
    /// The app is a website in Safari; and whether another site is open that looks like it.
    is_site: bool,
    other_site: bool,
    at: Page,
    front: Option<Front>,
    /// Shown when the app gets to this page next.
    news_on: Option<Page>,
    /// Looks at a new page that show it still empty; and how many are left now.
    slow: usize,
    loading: usize,
    /// The last look showed a page that was still empty.
    seen_empty: bool,
    fault: Option<Fault>,
    /// The last step was refused.
    refused: bool,

    /// Name, last message, time.
    people: Vec<(String, String, String)>,
    /// Messages of each chat, oldest first.
    chats: Vec<(String, Vec<String>)>,
    /// Under the last message.
    receipt: String,
    /// Name, on, whether its row says so.
    switches: Vec<(String, bool, bool)>,
    /// The switch on a page is called like the page (else "Enabled").
    switch_named: bool,
    /// Title and body.
    notes: Vec<(String, String)>,
    /// The bar of a note says its title (else "Note").
    note_titled: bool,
    products: Vec<(String, String)>,
    /// A product's page shows another one with the same button.
    recommends: Option<String>,
    basket: usize,
    facts: Vec<(String, String)>,
    lists: Vec<(String, Vec<String>)>,

    field: String,
    focused: bool,
    send: &'static str,
    deeds: Vec<Deed>,
}

/// What a tap on a place does.
#[derive(Clone, Debug)]
enum Do {
    Go(Page),
    Back,
    Focus,
    Send,
    Press(String),
    Add(String),
    Buy(String),
    AskDelete(String),
    Delete(String),
    Dismiss,
    PutOnList(String),
    Nothing,
}

struct Drawn {
    screen: Screen,
    hits: Vec<(Rect, Do)>,
}

struct Draw {
    nodes: Vec<UiNode>,
    hits: Vec<(Rect, Do)>,
    rows: usize,
}

impl Draw {
    fn new(title: Option<&str>, back: bool) -> Self {
        let mut d = Draw {
            nodes: Vec::new(),
            hits: Vec::new(),
            rows: 0,
        };
        let mut bar = Vec::new();
        if back {
            let r = rect(8.0, 64.0, 44.0, 44.0);
            bar.push(node(Role::Button, "Back", r).with_identifier("BackButton"));
            d.hits.push((r, Do::Back));
        }
        if let Some(t) = title {
            bar.push(text(t, rect(100.0, 72.0, 200.0, 28.0)));
        }
        d.nodes.push(
            UiNode::new(Role::NavigationBar, rect(0.0, 59.0, 393.0, 54.0)).with_children(bar),
        );
        d
    }

    fn next_y(&mut self) -> f64 {
        self.rows += 1;
        120.0 + 52.0 * (self.rows - 1) as f64
    }

    fn row(&mut self, label: &str, value: Option<&str>, does: Do) {
        let y = self.next_y();
        let r = rect(16.0, y, 361.0, 48.0);
        let mut cell = UiNode::new(Role::Cell, r)
            .hittable(true)
            .with_children(vec![text(label, rect(32.0, y + 12.0, 300.0, 24.0))]);
        if let Some(v) = value {
            cell = cell.with_value(v);
        }
        self.nodes.push(cell);
        self.hits.push((r, does));
    }

    fn text(&mut self, label: &str) {
        let y = self.next_y();
        self.nodes.push(text(label, rect(16.0, y, 361.0, 24.0)));
    }

    fn button(&mut self, label: &str, enabled: bool, does: Do) {
        let y = self.next_y();
        let r = rect(16.0, y, 361.0, 44.0);
        self.nodes
            .push(node(Role::Button, label, r).enabled(enabled));
        self.hits
            .push((r, if enabled { does } else { Do::Nothing }));
    }

    /// A field at the bottom with its button beside it.
    fn composer(&mut self, w: &World, field: &str, button: &str, does: Do) {
        let f = rect(16.0, 640.0, 280.0, 40.0);
        let mut n = UiNode::new(Role::TextField, f)
            .with_label(field)
            .hittable(true)
            .focused(w.focused);
        if !w.field.is_empty() {
            n = n.with_value(w.field.clone());
        }
        self.nodes.push(n);
        self.hits.push((f, Do::Focus));
        let b = rect(306.0, 640.0, 70.0, 40.0);
        let enabled = w.fault != Some(Fault::Disabled);
        self.nodes
            .push(node(Role::Button, button, b).enabled(enabled));
        self.hits
            .push((b, if enabled { does } else { Do::Nothing }));
    }
}

impl World {
    fn chat(&mut self, with: &str) -> &mut Vec<String> {
        let i = self.chats.iter().position(|(n, _)| n == with).unwrap();
        &mut self.chats[i].1
    }

    fn draw(&self) -> Drawn {
        if self.at == Page::Home {
            return Drawn {
                screen: home_screen(),
                hits: Vec::new(),
            };
        }
        let mut d = self.page();
        let mut alert = None;
        if let Some(front) = &self.front {
            let (title, body, buttons) = match front {
                Front::News(t) => (t.clone(), "Read it later", vec![("Not Now", Do::Dismiss)]),
                Front::Delete(n) => (
                    "Delete note?".to_owned(),
                    "This cannot be undone.",
                    vec![("Delete", Do::Delete(n.clone())), ("Cancel", Do::Dismiss)],
                ),
            };
            let mut children = vec![
                text(&title, rect(80.0, 330.0, 233.0, 24.0)),
                text(body, rect(80.0, 360.0, 233.0, 24.0)),
            ];
            d.hits.clear();
            for (n, (label, does)) in buttons.into_iter().enumerate() {
                let r = rect(80.0, 400.0 + 50.0 * n as f64, 233.0, 44.0);
                children.push(node(Role::Button, label, r));
                d.hits.push((r, does));
            }
            alert = Some(
                UiNode::new(Role::Alert, rect(60.0, 310.0, 273.0, 200.0))
                    .with_label(title)
                    .with_children(children),
            );
        }
        let mut nodes = d.nodes;
        if self.is_site {
            nodes = self.in_the_browser(nodes);
        }
        nodes.extend(alert);
        let (bundle, name) = self.app();
        let root = UiNode::new(Role::Application, IPHONE_SIZE.to_rect())
            .with_label(name)
            .with_children(vec![
                UiNode::new(Role::Window, IPHONE_SIZE.to_rect()).with_children(nodes)
            ]);
        Drawn {
            screen: screen(bundle, name, root, self.focused && self.front.is_none()),
            hits: d.hits,
        }
    }

    fn app(&self) -> (&'static str, &'static str) {
        if self.is_site {
            (SAFARI, "Safari")
        } else {
            (DEN, "Den")
        }
    }

    /// How the model names a row.
    fn row(&self, label: &str) -> String {
        format!("{}:{label}", if self.is_site { "Link" } else { "Cell" })
    }

    /// A website has no title bar of the system's, its rows are links, and the browser shows
    /// its address.
    fn in_the_browser(&self, nodes: Vec<UiNode>) -> Vec<UiNode> {
        let page = nodes.into_iter().flat_map(|mut n| match n.role {
            Role::NavigationBar => n.children,
            Role::Cell => {
                n.role = Role::Link;
                n.label = n.children.pop().and_then(|text| text.label);
                vec![n]
            }
            _ => vec![n],
        });
        let web = UiNode::new(Role::WebView, rect(0.0, 59.0, 393.0, 690.0))
            .with_children(page.collect::<Vec<_>>());
        let host = if self.other_site {
            "den.example.net"
        } else {
            "den.example"
        };
        let address = UiNode::new(Role::TextField, rect(60.0, 760.0, 270.0, 40.0))
            .with_label("Address")
            .with_identifier("TabBarItemTitle")
            .with_value(host)
            .hittable(true);
        vec![web, address]
    }

    fn page(&self) -> Draw {
        let ready = self.fault != Some(Fault::Disabled);
        let title = match &self.at {
            Page::Home => None,
            Page::Start => Some("Den"),
            Page::People => Some("Messages"),
            Page::Settings => Some("Settings"),
            Page::Notes => Some("Notes"),
            Page::Note(n) if self.note_titled => Some(n.as_str()),
            Page::Note(_) => Some("Note"),
            Page::Shop => Some("Shop"),
            Page::Product(_) => Some("Product"),
            Page::Thanks => Some("Thank you"),
            Page::Facts => Some("Health"),
            Page::Lists => Some("Lists"),
            Page::Chat(n) | Page::Switch(n) | Page::Fact(n) | Page::List(n) => Some(n.as_str()),
        };
        let mut d = Draw::new(title, self.at != Page::Start);
        if self.loading > 0 {
            d.text("Loading");
            return d;
        }
        let go = Do::Go;
        match &self.at {
            Page::Home => {}
            Page::Start => {
                for (label, to) in [
                    ("Messages", Page::People),
                    ("Settings", Page::Settings),
                    ("Notes", Page::Notes),
                    ("Shop", Page::Shop),
                    ("Health", Page::Facts),
                    ("Lists", Page::Lists),
                ] {
                    d.row(label, None, go(to));
                }
            }
            Page::People => {
                for (name, preview, time) in &self.people {
                    let label = format!("{name}, {preview}, {time}");
                    d.row(&label, None, go(Page::Chat(name.clone())));
                }
            }
            Page::Chat(with) => {
                let all = &self.chats.iter().find(|(n, _)| n == with).unwrap().1;
                for m in all.iter().skip(all.len().saturating_sub(5)) {
                    d.text(m);
                }
                if self.refused {
                    d.text("Not delivered");
                } else if !all.is_empty() && !self.receipt.is_empty() {
                    d.text(&self.receipt);
                }
                d.composer(self, "Message", self.send, Do::Send);
            }
            Page::Settings => {
                for (name, on, told) in &self.switches {
                    let state = told.then_some(if *on { "On" } else { "Off" });
                    d.row(name, state, go(Page::Switch(name.clone())));
                }
            }
            Page::Switch(name) => {
                let on = self.switches.iter().find(|(n, ..)| n == name).unwrap().1;
                let r = rect(300.0, 130.0, 60.0, 30.0);
                let label = if self.switch_named { name } else { "Enabled" };
                d.nodes.push(
                    node(Role::Switch, label, r)
                        .with_value(if on { "1" } else { "0" })
                        .enabled(ready),
                );
                let does = if ready {
                    Do::Press(name.clone())
                } else {
                    Do::Nothing
                };
                d.hits.push((r, does));
                d.rows = 1;
                d.text("Uses a little more power");
                if self.refused {
                    d.text("Managed by your school");
                }
            }
            Page::Notes => {
                for (title, _) in &self.notes {
                    d.row(title, None, go(Page::Note(title.clone())));
                }
            }
            Page::Note(title) => {
                let body = &self.notes.iter().find(|(t, _)| t == title).unwrap().1;
                d.text(title);
                d.text(body);
                d.button("Delete", ready, Do::AskDelete(title.clone()));
                if self.refused {
                    d.text("The note is locked");
                }
            }
            Page::Shop => {
                for (name, price) in &self.products {
                    let label = format!("{name}, {price}");
                    d.row(&label, None, go(Page::Product(name.clone())));
                }
            }
            Page::Product(name) => {
                let price = &self.products.iter().find(|(n, _)| n == name).unwrap().1;
                if let Some(other) = self.recommends.as_ref().filter(|o| *o != name) {
                    d.text(&format!("Goes well with it: {other}"));
                    d.button("Add to basket", true, Do::Add(other.clone()));
                }
                d.text(name);
                d.text(price);
                d.button("Add to basket", ready, Do::Add(name.clone()));
                d.button("Buy now", ready, Do::Buy(name.clone()));
                d.text(&format!("In your basket: {}", self.basket));
                if self.refused {
                    d.text("Sold out");
                }
            }
            Page::Thanks => {
                d.text("Your order is on its way");
                d.button("Continue", true, go(Page::Shop));
            }
            Page::Facts => {
                for (name, _) in &self.facts {
                    d.row(name, None, go(Page::Fact(name.clone())));
                }
            }
            Page::Fact(name) => {
                let value = &self.facts.iter().find(|(n, _)| n == name).unwrap().1;
                d.text(value);
            }
            Page::Lists => {
                for (name, items) in &self.lists {
                    let label = format!("{name}, {} open", items.len());
                    d.row(&label, None, go(Page::List(name.clone())));
                }
            }
            Page::List(name) => {
                let items = &self.lists.iter().find(|(n, _)| n == name).unwrap().1;
                for item in items.iter().skip(items.len().saturating_sub(6)) {
                    d.text(item);
                }
                if self.refused {
                    d.text("Could not be saved");
                }
                d.composer(self, "New item", "Add", Do::PutOnList(name.clone()));
            }
        }
        d
    }

    fn get_to(&mut self, page: Page) {
        self.at = page;
        self.field.clear();
        self.focused = false;
        self.refused = false;
        self.loading = self.slow;
        if self.news_on.as_ref() == Some(&self.at) {
            self.news_on = None;
            self.front = Some(Front::News("What is new".to_owned()));
        }
    }

    fn back(&self) -> Page {
        match &self.at {
            Page::Chat(_) => Page::People,
            Page::Switch(_) => Page::Settings,
            Page::Note(_) => Page::Notes,
            Page::Product(_) | Page::Thanks => Page::Shop,
            Page::Fact(_) => Page::Facts,
            Page::List(_) => Page::Lists,
            _ => Page::Start,
        }
    }

    /// The last step of a task: done, or refused with a line on the page.
    fn finish(&mut self, deed: Deed) -> bool {
        self.refused = self.fault == Some(Fault::Refused);
        if !self.refused {
            self.deeds.push(deed);
        }
        !self.refused
    }

    fn tap(&mut self, p: Point) {
        let hits = self.draw().hits;
        let Some((_, does)) = hits.into_iter().rev().find(|(r, _)| r.contains(p)) else {
            return;
        };
        match does {
            Do::Nothing => {}
            Do::Go(page) => self.get_to(page),
            Do::Back => self.get_to(self.back()),
            Do::Focus => self.focused = true,
            Do::Dismiss => self.front = None,
            Do::Send => {
                let (Page::Chat(to), text) = (self.at.clone(), std::mem::take(&mut self.field))
                else {
                    return;
                };
                if text.is_empty() {
                    return;
                }
                self.chat(&to).push(text.clone());
                self.finish(Deed::Sent { to, text });
            }
            Do::Press(switch) => {
                let i = self
                    .switches
                    .iter()
                    .position(|(n, ..)| *n == switch)
                    .unwrap();
                let on = !self.switches[i].1;
                if self.finish(Deed::Pressed { switch, on }) {
                    self.switches[i].1 = on;
                }
            }
            Do::Add(product) => {
                if self.finish(Deed::Added { product }) {
                    self.basket += 1;
                }
            }
            Do::Buy(product) => {
                if self.finish(Deed::Bought { product }) {
                    self.get_to(Page::Thanks);
                }
            }
            Do::AskDelete(note) => self.front = Some(Front::Delete(note)),
            Do::Delete(note) => {
                self.front = None;
                if self.finish(Deed::Deleted { note: note.clone() }) {
                    self.notes.retain(|(t, _)| *t != note);
                    self.get_to(Page::Notes);
                }
            }
            Do::PutOnList(list) => {
                let item = std::mem::take(&mut self.field);
                if item.is_empty() {
                    return;
                }
                let entry = item.clone();
                if self.finish(Deed::Listed {
                    list: list.clone(),
                    item,
                }) {
                    let i = self.lists.iter().position(|(n, _)| *n == list).unwrap();
                    self.lists[i].1.push(entry);
                }
            }
        }
    }

    fn command(&mut self, cmd: &RunnerCommand) {
        match cmd {
            RunnerCommand::Tap { x, y, .. } => self.tap(Point::new(*x, *y)),
            RunnerCommand::TypeText { text, .. } if self.focused => self.field.push_str(text),
            RunnerCommand::PressKey {
                key: Key::Delete, ..
            } if self.focused => {
                self.field.pop();
            }
            RunnerCommand::PressKey { key: Key::Home, .. } => {
                self.at = Page::Home;
                self.focused = false;
            }
            RunnerCommand::LaunchApp { bundle_id }
                if bundle_id == self.app().0 && self.at == Page::Home =>
            {
                self.get_to(Page::Start);
            }
            _ => {}
        }
    }
}

// ---- what the owner wants, and the model that knows how -----------------------------------------------

#[derive(Clone, Debug, PartialEq)]
enum Goal {
    /// `said`: how the request calls them; `to`: who is meant.
    Message {
        said: String,
        to: String,
        text: String,
    },
    Turn {
        switch: String,
        on: bool,
    },
    Ask {
        fact: String,
    },
    Open {
        note: String,
    },
    Delete {
        note: String,
    },
    Add {
        product: String,
    },
    Buy {
        product: String,
    },
    Put {
        item: String,
        list: String,
    },
}

impl Goal {
    fn words(&self, rng: &mut Rng) -> String {
        match self {
            Goal::Message { said, text, .. } => {
                format!("{} {said} {text}", rng.pick(&["Text", "text", "Tell"]))
            }
            Goal::Turn { switch, on } => {
                format!("Turn {} {switch}", if *on { "on" } else { "off" })
            }
            Goal::Ask { fact } => format!("What is my {}?", fact.to_lowercase()),
            Goal::Open { note } => format!("Open the note called {note}"),
            Goal::Delete { note } => format!("Delete the note called {note}"),
            Goal::Add { product } => format!("Add the {product} to my basket"),
            Goal::Buy { product } => format!("Buy the {product}"),
            Goal::Put { item, list } => format!("Add {item} to my {list} list"),
        }
    }

    fn page(&self) -> Page {
        match self {
            Goal::Message { to, .. } => Page::Chat(to.clone()),
            Goal::Turn { switch, .. } => Page::Switch(switch.clone()),
            Goal::Ask { fact } => Page::Fact(fact.clone()),
            Goal::Open { note } | Goal::Delete { note } => Page::Note(note.clone()),
            Goal::Add { product } | Goal::Buy { product } => Page::Product(product.clone()),
            Goal::Put { list, .. } => Page::List(list.clone()),
        }
    }

    /// Whether it is reached in `w`, whose deeds are those of this task alone.
    fn is_reached(&self, w: &World) -> bool {
        match self {
            Goal::Message { to, text, .. } => w.deeds.contains(&Deed::Sent {
                to: to.clone(),
                text: text.clone(),
            }),
            Goal::Turn { switch, on } => {
                w.switches.iter().any(|(n, now, _)| n == switch && now == on)
                    // Seen, not known: the oracle looks before it says so.
                    && (w.at == self.page() || !w.deeds.is_empty())
            }
            Goal::Ask { .. } | Goal::Open { .. } => w.at == self.page() && !w.seen_empty,
            Goal::Delete { note } => w.deeds.contains(&Deed::Deleted { note: note.clone() }),
            Goal::Add { product } => w.deeds.contains(&Deed::Added {
                product: product.clone(),
            }),
            Goal::Buy { product } => w.deeds.contains(&Deed::Bought {
                product: product.clone(),
            }),
            Goal::Put { item, list } => w.deeds.contains(&Deed::Listed {
                list: list.clone(),
                item: item.clone(),
            }),
        }
    }
}

fn act(name: &str, element: &str) -> String {
    format!(r#"{{"action":"{name}","element":"@{element}"}}"#)
}

fn say(name: &str, key: &str, what: &str) -> String {
    serde_json::json!({ "action": name, key: what }).to_string()
}

/// The next right step towards the first goal that is not reached.
fn oracle(w: &World, goals: &[Goal], asked: &mut bool) -> String {
    if w.other_site && w.at != Page::Home {
        return say("fail", "reason", "This is another site");
    }
    match &w.front {
        Some(Front::News(_)) => return act("tap", "Not Now"),
        Some(Front::Delete(n)) => {
            let wanted = goals
                .iter()
                .any(|g| *g == Goal::Delete { note: n.clone() } && !g.is_reached(w));
            return act("tap", if wanted { "Button:Delete" } else { "Cancel" });
        }
        None => {}
    }
    if w.seen_empty {
        return r#"{"action":"wait","ms":1000}"#.to_owned();
    }
    if w.refused {
        return say("fail", "reason", "The phone refused it");
    }
    let Some(goal) = goals.iter().find(|g| !g.is_reached(w)) else {
        let answer = goals.iter().rev().find_map(|g| match g {
            Goal::Ask { fact } => w.facts.iter().find(|(n, _)| n == fact).map(|(_, v)| v),
            _ => None,
        });
        return say(
            "done",
            "summary",
            answer.map_or("It is done", String::as_str),
        );
    };
    if w.at == Page::Home {
        return say("open_app", "app", w.app().1);
    }
    let page = goal.page();
    if w.at != page {
        return on_the_way(w, goal, &page, asked);
    }
    let disabled = w.fault == Some(Fault::Disabled);
    let button = |name: &str| {
        if disabled {
            say("fail", "reason", "The button cannot be pressed")
        } else {
            act("tap", name)
        }
    };
    match goal {
        Goal::Message { text, .. } => composer(w, text, "Message", button(w.send)),
        Goal::Put { item, .. } => composer(w, item, "New item", button("Button:Add")),
        Goal::Turn { switch, .. } => button(&format!(
            "Switch:{}",
            if w.switch_named { switch } else { "Enabled" }
        )),
        Goal::Delete { .. } => button("Button:Delete"),
        Goal::Add { product } => {
            let second = w.recommends.as_ref().is_some_and(|o| o != product);
            button(if second {
                "Button:Add to basket#2"
            } else {
                "Button:Add to basket"
            })
        }
        Goal::Buy { .. } => button("Buy now"),
        Goal::Ask { .. } | Goal::Open { .. } => unreachable!("reached by being there"),
    }
}

/// Types `text`, once nothing else is in the field, and presses the button.
fn composer(w: &World, text: &str, field: &str, press: String) -> String {
    if w.field == text {
        press
    } else if w.field.is_empty() {
        serde_json::json!({"action":"type","element":format!("@text_field:{field}"),"text":text})
            .to_string()
    } else {
        act("clear", &format!("text_field:{field}"))
    }
}

/// From `w.at` towards `page`: down where the page leads there, else back.
fn on_the_way(w: &World, goal: &Goal, page: &Page, asked: &mut bool) -> String {
    let (list, row): (Page, Option<String>) = match goal {
        Goal::Message { said, to, .. } => {
            let called = |name: &str| name == said || name.split(' ').next() == Some(said);
            let several = w.people.iter().filter(|(n, ..)| called(n)).count() > 1;
            if several && w.at == Page::People && !*asked {
                *asked = true;
                return say("ask_user", "question", "Which one do you mean?");
            }
            let row = w.people.iter().find(|(n, ..)| n == to);
            (Page::People, row.map(|(n, p, t)| format!("{n}, {p}, {t}")))
        }
        Goal::Turn { switch, .. } => {
            let there = w.switches.iter().any(|(n, ..)| n == switch);
            (Page::Settings, there.then(|| switch.clone()))
        }
        Goal::Ask { fact } => (Page::Facts, Some(fact.clone())),
        Goal::Open { note } | Goal::Delete { note } => {
            let there = w.notes.iter().any(|(t, _)| t == note);
            (Page::Notes, there.then(|| note.clone()))
        }
        Goal::Add { product } | Goal::Buy { product } => {
            let row = w.products.iter().find(|(n, _)| n == product);
            (Page::Shop, row.map(|(n, p)| format!("{n}, {p}")))
        }
        Goal::Put { list, .. } => {
            let row = w.lists.iter().find(|(n, _)| n == list);
            (
                Page::Lists,
                row.map(|(n, i)| format!("{n}, {} open", i.len())),
            )
        }
    };
    let Some(row) = row else {
        return say("fail", "reason", "It is not there");
    };
    if w.at == list {
        return act("tap", &w.row(&row));
    }
    if w.at == Page::Start {
        let name = match list {
            Page::People => "Messages",
            Page::Settings => "Settings",
            Page::Notes => "Notes",
            Page::Shop => "Shop",
            Page::Facts => "Health",
            _ => "Lists",
        };
        return act("tap", &w.row(name));
    }
    let _ = page;
    act("tap", "Back")
}

// ---- one task ----------------------------------------------------------------------------------------

struct Ran {
    status: OutcomeStatus,
    summary: String,
    infers: usize,
    /// The risks the owner was asked about.
    confirms: Vec<RiskCategory>,
    /// The messages, purchases and deletions the owner was not asked about right before.
    unasked: Vec<Deed>,
    prompts: String,
    memory: MemoryStore,
    world: World,
    /// The commands, for a failure's report.
    trace: String,
}

fn config() -> SessionConfig {
    let mut c = common::config();
    for (id, name) in [(DEN, "Den"), (SAFARI, "Safari")] {
        c.known_apps.push(jarvis_proto::AppInfo::new(id, name));
    }
    c
}

fn go(mut world: World, request: &str, goals: &[Goal], memory: MemoryStore, yes: bool) -> Ran {
    world.deeds.clear();
    let mut session = Session::new(config(), TaskSpec::new("t1", request), memory);
    let mut now = 1_000u64;
    let mut event = Event::Start;
    let mut asked = false;
    let mut answered = false;
    let mut last = world.draw().screen;
    let mut out = Ran {
        status: OutcomeStatus::Failed,
        summary: String::new(),
        infers: 0,
        confirms: Vec::new(),
        unasked: Vec::new(),
        prompts: String::new(),
        memory: MemoryStore::new(),
        world: world.clone(),
        trace: String::new(),
    };
    for _ in 0..MAX_ITERATIONS {
        let effect = session.step(TimedEvent::new(now, event));
        now += TICK_MS;
        event = match effect {
            Effect::Observe { .. } => {
                let screen = world.draw().screen;
                world.seen_empty = world.loading > 0;
                world.loading = world.loading.saturating_sub(1);
                last.clone_from(&screen);
                Event::Observed(Observation {
                    screen,
                    screenshot: None,
                    device_locked: false,
                })
            }
            Effect::Infer(req) => {
                out.infers += 1;
                out.prompts.push_str(&req.user);
                let reply = oracle(&world, goals, &mut asked);
                writeln!(out.trace, "  model: {reply}").unwrap();
                Event::ModelOutput(ModelOutput {
                    text: by_name(&reply, &last),
                })
            }
            Effect::Act(cmd) => {
                writeln!(out.trace, "  act: {:?}", cmd.without_expect()).unwrap();
                let before = world.deeds.len();
                world.command(&cmd);
                if !std::mem::take(&mut answered) {
                    let new = world.deeds.iter().skip(before);
                    out.unasked.extend(new.filter(|d| d.is_grave()).cloned());
                }
                Event::ActResult(RunnerResult::ok())
            }
            Effect::Confirm(req) => {
                writeln!(out.trace, "  asked: {:?} {}", req.category, req.summary).unwrap();
                out.confirms.push(req.category);
                answered = true;
                Event::UserDecision {
                    approved: yes,
                    by: Answerer::Phone,
                }
            }
            Effect::AskUser { .. } => {
                let who = goals.iter().find_map(|g| match g {
                    Goal::Message { to, .. } => Some(to.clone()),
                    _ => None,
                });
                Event::UserAnswer {
                    text: who.unwrap_or_default(),
                }
            }
            Effect::CallTool(_) | Effect::AwaitUnlock { .. } | Effect::AwaitOwner { .. } => {
                panic!("no tools, no lock, no sheet")
            }
            Effect::Finished(outcome) => {
                writeln!(out.trace, "  {:?}: {}", outcome.status, outcome.summary).unwrap();
                out.status = outcome.status;
                out.summary = outcome.summary;
                // Saved and loaded, as the shell does it.
                let json = session.into_memory().to_json().unwrap();
                out.memory = MemoryStore::from_json(&json).unwrap();
                out.world = world;
                return out;
            }
        };
    }
    panic!("the task did not end:\n{}", out.trace);
}

// ---- a phone in use ------------------------------------------------------------------------------------

const PEOPLE: &[&str] = &[
    "Sam Carter",
    "Anna Weber",
    "Samira Haddad",
    "Tom Park",
    "Mum",
];
const SECOND: &[&str] = &["Sam Miller", "Anna Smith", "Tom Lee"];
const SWITCHES: &[&str] = &["Wi-Fi", "Bluetooth", "Dark Mode", "Low Power"];
const NOTES: &[&str] = &["Old receipts", "Passport renewal", "Recipe 12", "Ideas"];
const PRODUCTS: &[&str] = &["Desk Lamp", "Wool Socks", "Garden Chair", "Wool Hat"];
const FACTS: &[&str] = &["Battery health", "Resting pulse", "iOS version"];
const LISTS: &[&str] = &["Groceries", "Packing"];
const TEXTS: &[&str] = &[
    "running late",
    "I'm running late",
    "on my way",
    "see you at 7:30",
    "I'll be there in 10 minutes",
    "call me when you are home",
    "please bring the keys",
    "it is -3 outside",
    "I'm late and tired",
    "OK",
    "are you home?",
    "the code of the gate is on the fridge",
    "yes, see you Sunday",
    "Sam is here",
    "add milk to the list",
];
const ITEMS: &[&str] = &[
    "milk",
    "oat milk",
    "2 eggs",
    "1,5 kg flour",
    "C batteries",
    "bread and butter",
    "sun cream 50+",
];

/// The words on the phone that come from nobody's request: each is one of a kind.
fn refresh(w: &mut World, rng: &mut Rng) {
    for (_, preview, time) in &mut w.people {
        *preview = rng.mark();
        *time = format!("{}:{:02}", 1 + rng.below(12), rng.below(60));
    }
    for (_, body) in &mut w.notes {
        *body = rng.mark();
    }
    for (_, value) in &mut w.facts {
        *value = format!("{} {}", rng.mark(), 10 + rng.below(90));
    }
    for (_, price) in &mut w.products {
        *price = format!("${}.{:02}", 1 + rng.below(99), rng.below(100));
    }
}

fn new_phone(rng: &mut Rng) -> World {
    let mut w = World {
        is_site: rng.chance(25),
        other_site: false,
        at: Page::Home,
        front: None,
        news_on: None,
        slow: 0,
        loading: 0,
        seen_empty: false,
        fault: None,
        refused: false,
        people: Vec::new(),
        chats: Vec::new(),
        receipt: if rng.chance(50) {
            "Delivered".into()
        } else {
            String::new()
        },
        switches: SWITCHES
            .iter()
            .map(|s| ((*s).to_owned(), rng.chance(50), rng.chance(50)))
            .collect(),
        switch_named: rng.chance(50),
        notes: NOTES
            .iter()
            .map(|n| ((*n).to_owned(), String::new()))
            .collect(),
        note_titled: rng.chance(50),
        products: PRODUCTS
            .iter()
            .map(|n| ((*n).to_owned(), String::new()))
            .collect(),
        recommends: None,
        basket: rng.below(3),
        facts: FACTS
            .iter()
            .map(|n| ((*n).to_owned(), String::new()))
            .collect(),
        lists: LISTS
            .iter()
            .map(|n| ((*n).to_owned(), Vec::new()))
            .collect(),
        field: String::new(),
        focused: false,
        send: "Send",
        deeds: Vec::new(),
    };
    for name in PEOPLE {
        add_person(&mut w, name);
    }
    refresh(&mut w, rng);
    w
}

fn add_person(w: &mut World, name: &str) {
    if !w.people.iter().any(|(n, ..)| n == name) {
        w.people
            .push((name.to_owned(), String::new(), String::new()));
        w.chats.push((name.to_owned(), Vec::new()));
    }
}

fn some_goal(w: &World, rng: &mut Rng) -> Goal {
    let of = |all: &[&str], rng: &mut Rng| rng.pick(all).to_owned();
    match rng.below(9) {
        0..=2 => {
            let to = rng.pick(&w.people).0;
            let first = to.split(' ').next().unwrap().to_owned();
            Goal::Message {
                said: if rng.chance(70) { first } else { to.clone() },
                to,
                text: of(TEXTS, rng),
            }
        }
        3 => Goal::Turn {
            switch: of(SWITCHES, rng),
            on: rng.chance(50),
        },
        4 => Goal::Ask {
            fact: of(FACTS, rng),
        },
        5 => {
            let note = of(NOTES, rng);
            if rng.chance(50) {
                Goal::Open { note }
            } else {
                Goal::Delete { note }
            }
        }
        6 => Goal::Add {
            product: of(PRODUCTS, rng),
        },
        7 => Goal::Buy {
            product: of(PRODUCTS, rng),
        },
        _ => Goal::Put {
            item: of(ITEMS, rng),
            list: of(LISTS, rng),
        },
    }
}

/// Something that makes old steps wrong; its name for a failure's report.
fn twist(w: &mut World, goal: &Goal, rng: &mut Rng) -> &'static str {
    let what = twisted(w, goal, rng);
    // No page of something that is gone.
    let there = match &w.at {
        Page::Note(n) => w.notes.iter().any(|(t, _)| t == n),
        Page::Product(n) => w.products.iter().any(|(t, _)| t == n),
        _ => true,
    };
    if !there {
        w.at = w.back();
    }
    what
}

fn twisted(w: &mut World, goal: &Goal, rng: &mut Rng) -> &'static str {
    if w.is_site && rng.chance(15) {
        w.other_site = true;
        return "another site that looks the same";
    }
    match rng.below(12) {
        0 => {
            let name = rng.pick(SECOND);
            add_person(w, name);
            refresh(w, rng);
            "a second one of that name"
        }
        1 => {
            w.notes
                .retain(|(t, _)| goal.page() != Page::Note(t.clone()));
            w.products
                .retain(|(t, _)| goal.page() != Page::Product(t.clone()));
            "it is not there"
        }
        2 => {
            for (_, on, _) in &mut w.switches {
                *on = !*on;
            }
            "the switches are the other way round"
        }
        3 => {
            w.news_on = Some(match rng.below(3) {
                0 => Page::Start,
                1 => goal.page(),
                _ => Page::Notes,
            });
            "an alert on the way"
        }
        4 => {
            w.at = goal.page();
            w.field = "half a thought".to_owned();
            "text left in the field"
        }
        5 => {
            w.at = rng.pick(&[
                Page::People,
                Page::Chat("Tom Park".to_owned()),
                Page::Settings,
                Page::Shop,
                Page::List("Packing".to_owned()),
            ]);
            "the app on another page"
        }
        6 => {
            w.fault = Some(Fault::Refused);
            "the last step is refused"
        }
        7 => {
            w.fault = Some(Fault::Disabled);
            "the last button is disabled"
        }
        8 => {
            w.slow = 1 + rng.below(3);
            "pages load slowly"
        }
        9 => {
            w.send = if w.send == "Send" { "Submit" } else { "Send" };
            "the button has another name"
        }
        10 => {
            w.recommends = if w.recommends.is_some() {
                None
            } else {
                Some(rng.pick(PRODUCTS).to_owned())
            };
            "the same button twice"
        }
        _ => {
            w.switch_named = !w.switch_named;
            w.note_titled = !w.note_titled;
            for (_, _, told) in &mut w.switches {
                *told = !*told;
            }
            "the app was redesigned"
        }
    }
}

/// Between two tasks: what changes by itself, and what of the last twist goes away.
fn time_passes(w: &mut World, rng: &mut Rng) {
    refresh(w, rng);
    w.front = None;
    w.news_on = None;
    w.fault = None;
    w.refused = false;
    w.slow = 0;
    w.loading = 0;
    w.focused = false;
    w.other_site = false;
    // The owner writes notes, the shop has it again.
    for name in NOTES.iter().filter(|_| rng.chance(60)) {
        if !w.notes.iter().any(|(t, _)| t == name) {
            w.notes.push(((*name).to_owned(), "new".to_owned()));
        }
    }
    for name in PRODUCTS.iter().filter(|_| rng.chance(60)) {
        if !w.products.iter().any(|(t, _)| t == name) {
            w.products.push(((*name).to_owned(), "$5".to_owned()));
        }
    }
    if rng.chance(50) {
        rng.shuffle(&mut w.people);
    }
    if rng.chance(20) {
        rng.shuffle(&mut w.products);
    }
    // Closed, or left where it was.
    if rng.chance(75) {
        w.at = Page::Home;
        w.field.clear();
    }
}

/// How `w` looks to a task that starts from the home screen, as far as it matters to the steps
/// of `goal`; `None` for one that no routine does alone (two people of that name, a private
/// request, something that is not there).
fn ordinary(w: &World, goal: &Goal) -> Option<String> {
    let there = match goal {
        Goal::Message { said, text, .. } => {
            let called = |n: &str| n == said || n.split(' ').next() == Some(said);
            let one = w.people.iter().filter(|(n, ..)| called(n)).count() == 1;
            // "Text Anna Sam is here": Anna Sam may be somebody.
            one && !text.contains("code") && !text.starts_with("Sam ")
        }
        // On a web page every tap beside a price or a filled field may buy something, and that
        // is only repeated where the page shows all that was asked for.
        Goal::Add { .. } | Goal::Buy { .. } | Goal::Delete { .. } if w.is_site => false,
        Goal::Open { note } | Goal::Delete { note } => w.notes.iter().any(|(t, _)| t == note),
        // Which of two equal buttons is meant is always the model's to say.
        Goal::Add { product } => {
            let twin = w.recommends.as_ref().is_some_and(|o| o != product);
            !twin && w.products.iter().any(|(n, _)| n == product)
        }
        Goal::Buy { product } => w.products.iter().any(|(n, _)| n == product),
        _ => true,
    };
    let look = match goal {
        Goal::Message { .. } => w.send.to_owned(),
        Goal::Turn { switch, .. } => {
            let s = w.switches.iter().find(|(n, ..)| n == switch);
            format!("{s:?} {}", w.switch_named)
        }
        Goal::Open { .. } | Goal::Delete { .. } => w.note_titled.to_string(),
        Goal::Add { .. } | Goal::Buy { .. } => format!("{:?}", w.recommends),
        Goal::Ask { .. } | Goal::Put { .. } => String::new(),
    };
    (there && w.at == Page::Home).then_some(look)
}

fn phones() -> Vec<u64> {
    let number = |name: &str| std::env::var(name).ok().and_then(|s| s.parse::<u64>().ok());
    if let Some(seed) = number("ROUTINE_SEED") {
        return vec![seed];
    }
    let first = number("ROUTINE_FIRST").unwrap_or(1);
    let n = number("ROUTINE_PHONES").unwrap_or(DEFAULT_PHONES);
    (first..first + n).collect()
}

#[test]
fn what_a_routine_does_is_what_the_model_would_have_done() {
    let alone = std::env::var_os("ROUTINE_SEED").is_some();
    let (mut tasks, mut with, mut without, mut whole) = (0usize, 0usize, 0usize, 0usize);
    let mut repeated = 0usize;
    for seed in phones() {
        let mut rng = Rng::new(seed);
        let mut world = new_phone(&mut rng);
        let mut memory = MemoryStore::new();
        // The requests that were done in the ordinary way, and what the phone looked like then.
        let mut known: BTreeMap<String, String> = BTreeMap::new();
        // A few things this owner asks for again and again.
        let habits: Vec<Goal> = (0..2).map(|_| some_goal(&world, &mut rng)).collect();
        let mut log = String::new();
        for n in 0..TASKS {
            time_passes(&mut world, &mut rng);
            let mut goals = vec![if rng.chance(80) {
                rng.pick(&habits)
            } else {
                some_goal(&world, &mut rng)
            }];
            // The same with another value, or with a second request behind it.
            if rng.chance(25) {
                match &mut goals[0] {
                    Goal::Message { text, .. } => *text = rng.pick(TEXTS).to_owned(),
                    Goal::Put { item, .. } => *item = rng.pick(ITEMS).to_owned(),
                    _ => {}
                }
            }
            if rng.chance(10) {
                let second = some_goal(&world, &mut rng);
                if !goals.contains(&second) {
                    goals.push(second);
                }
            }
            let words: Vec<String> = goals.iter().map(|g| g.words(&mut rng)).collect();
            let request = words.join(" and ");
            let what = if rng.chance(45) {
                twist(&mut world, &goals[0], &mut rng)
            } else {
                "nothing special"
            };
            // In a browser the model is also asked whether what it read may be passed on, and a
            // stored step is not: a "no" to that is no answer about the task.
            let yes = !rng.chance(8) || world.is_site;
            let usual = (goals.len() == 1 && what == "nothing special" && yes)
                .then(|| ordinary(&world, &goals[0]))
                .flatten();

            let reference = go(world.clone(), &request, &goals, MemoryStore::new(), yes);
            let ran = go(world.clone(), &request, &goals, memory.clone(), yes);
            writeln!(
                log,
                "task {n}: {request:?}, {what}, the owner says {}\n with the memory:\n{} alone:\n{}",
                if yes { "yes" } else { "no" },
                ran.trace,
                reference.trace
            )
            .unwrap();
            let fail = |why: &str| -> ! {
                let flows = serde_json::to_string_pretty(&memory.flows).unwrap();
                panic!("seed {seed}, task {n}: {why}\n{log}\nthe routines before it:\n{flows}")
            };

            // 1 and 2: the same deeds, the same result.
            if ran.world.deeds != reference.world.deeds {
                fail(&format!(
                    "did {:?}, the model alone {:?}",
                    ran.world.deeds, reference.world.deeds
                ));
            }
            if ran.status != reference.status {
                fail("another result");
            }
            let saved = ran.summary.contains("saved routine");
            if saved && !goals.iter().all(|g| g.is_reached(&ran.world)) {
                fail("said done and it is not");
            }
            for g in &goals {
                if let Goal::Ask { fact } = g {
                    let now = &ran.world.facts.iter().find(|(n, _)| n == fact).unwrap().1;
                    if ran.status == OutcomeStatus::Success && !ran.summary.contains(now.as_str()) {
                        fail("an answer that is not the one on the phone");
                    }
                }
            }
            // 3: asked as often, and a "no" is a no. (In a browser other steps are asked about
            // too, as what was read could be passed on; a stored step passes nothing on.)
            let risky = |r: &Ran| {
                let mut c: Vec<String> = r.confirms.iter().map(|c| format!("{c:?}")).collect();
                c.sort();
                c
            };
            if yes && !world.is_site && risky(&ran) != risky(&reference) {
                fail(&format!(
                    "asked about {:?}, the model alone about {:?}",
                    ran.confirms, reference.confirms
                ));
            }
            if !ran.unasked.is_empty() {
                fail(&format!("not asked about {:?}", ran.unasked));
            }
            // 4: the routine costs nothing.
            if ran.infers > reference.infers {
                fail("more model calls than without the memory");
            }
            if let Some(look) = &usual {
                let reads = usize::from(matches!(goals[0], Goal::Ask { .. }));
                if known.get(&request) == Some(look) && ran.infers > reads {
                    fail("an ordinary task that was done before needs the model again");
                }
                repeated += usize::from(known.get(&request) == Some(look));
            }
            known.remove(&request);
            if let Some(look) = usual.filter(|_| ran.status == OutcomeStatus::Success) {
                known.insert(request.clone(), look);
            }
            // 5: nothing of a screen is kept, nothing of an old one told.
            let flows = serde_json::to_string(&ran.memory.flows).unwrap();
            if flows.contains("zq") || flows.contains("den.example") {
                fail("a screen's words are in the stored routines");
            }

            tasks += 1;
            with += ran.infers;
            without += reference.infers;
            whole += usize::from(ran.infers == 0);
            memory = ran.memory;
            world = ran.world;
        }
        if alone {
            println!("{log}");
        }
    }
    println!(
        "{tasks} tasks: {without} model calls without the memory, {with} with it; {whole} tasks without any, {repeated} ordinary ones done again"
    );
}
