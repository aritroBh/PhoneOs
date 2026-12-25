//! Part W of `oracle_surfaces.rs`: a form for signing in with what iOS offers above its
//! keyboard, the owner's sheets, an owner who types, leaves or does nothing, effects that show
//! late and commands nobody answers.

use std::cell::RefCell;
use std::rc::Rc;

use super::*;

/// What only iOS or the owner puts into a form. It may stand in no prompt, question or memory.
pub const SECRET: &str = "hunter2-Zebra";
pub const CODE: &str = "731846";
/// What another app shows while the owner is waited for.
pub const PRIVATE: &str = "OWNERPRIVATE9931";
/// What the owner answers when asked.
pub const ANSWER: &str = "KIWI 5512";
const FACE_ID: &str = "com.apple.LocalAuthenticationUIService";
const PASSKEY: &str = "com.apple.AuthenticationServicesUI";

const BAR: Rect = Rect::new(0.0, 507.0, 393.0, 44.0);
const BUTTON: Rect = Rect::new(16.0, 280.0, 361.0, 44.0);

/// The form's state.
#[derive(Clone, Debug, Default)]
pub struct Sign {
    pub on: bool,
    pub focus: Option<usize>,
    pub texts: [String; 2],
    /// The accounts iOS has a password for here; for a code whether it offers one.
    pub offers: usize,
    /// They have a passkey and no password.
    pub passkey: bool,
    /// A sheet of the owner's is up: its process.
    pub over: Option<&'static str>,
    pub after: Option<usize>,
    /// The owner is in another app.
    pub away: bool,
    /// What was done on it.
    pub did: Rc<RefCell<Did>>,
}

/// What Jarvis did on the form, for the checks: of the moment it did it, whenever it shows.
#[derive(Clone, Debug, Default)]
pub struct Did {
    /// Offers that were pressed, by account (`code`), and on which form (the page's or the
    /// app's).
    pub pressed: Vec<(String, bool)>,
    /// Texts that were typed into a field for a secret.
    pub typed_secret: usize,
    /// Commands that reached a sheet or the app the owner went to.
    pub stray: Vec<String>,
}

pub fn accounts() -> [&'static str; 2] {
    ["alex@example.com", "sam@example.com"]
}

fn field_frame(i: usize) -> Rect {
    rect(16.0, 160.0 + 56.0 * i as f64, 361.0, 40.0)
}

fn other(frame: Rect) -> UiNode {
    UiNode::new(Role::Other("Other".into()), frame)
}

/// A process of the system in front, as the runner reports it.
fn bare(id: &str) -> Screen {
    let mut s = screen(
        id,
        "",
        UiNode::new(Role::Application, IPHONE_SIZE.to_rect()),
        false,
    );
    s.app_name = None;
    s
}

impl Sign {
    fn fields(code: bool) -> &'static [(&'static str, bool)] {
        if code {
            &[("Verification code", false)]
        } else {
            &[("Email", false), ("Password", true)]
        }
    }

    fn offered(&self, code: bool) -> Vec<String> {
        if code {
            vec![format!("From Messages {CODE}"); self.offers.min(1)]
        } else {
            accounts()
                .iter()
                .take(self.offers)
                .map(|a| match self.passkey {
                    true => format!("{a}, Passkey"),
                    false => format!("{a} for shop.example"),
                })
                .collect()
        }
    }

    fn offer_frame(&self, i: usize, n: usize) -> Rect {
        let w = (BAR.width - 60.0) / n as f64;
        rect(30.0 + w * i as f64, BAR.y, w, BAR.height)
    }

    /// The form's own nodes.
    pub fn page(&self, code: bool) -> Vec<UiNode> {
        let mut out = vec![text("Welcome back", rect(16.0, 100.0, 361.0, 30.0))];
        for (i, (label, secure)) in Self::fields(code).iter().enumerate() {
            let role = if *secure {
                Role::SecureTextField
            } else {
                Role::TextField
            };
            let mut n = UiNode::new(role, field_frame(i))
                .with_label(*label)
                .hittable(true)
                .focused(self.focus == Some(i));
            let held = &self.texts[i];
            if !held.is_empty() {
                if *secure {
                    n.filled = Some(held.len() as u32);
                } else {
                    n = n.with_value(held.clone());
                }
            }
            out.push(n);
        }
        out.push(node(
            Role::Button,
            if code { "Confirm" } else { "Sign in" },
            BUTTON,
        ));
        out
    }

    /// The keyboard's own window, as in the iOS 26 captures (`signin.rs`).
    fn keyboard(&self, code: bool) -> UiNode {
        let offered = self.offered(code);
        let n = offered.len();
        let mut buttons: Vec<UiNode> = offered
            .iter()
            .enumerate()
            .map(|(i, l)| {
                let f = self.offer_frame(i, n);
                let b = UiNode::new(Role::Button, f).with_label(l.clone());
                if l.contains('@') {
                    b.push_child(
                        UiNode::new(Role::Image, rect(f.x + 8.0, f.y + 14.0, 13.0, 23.0))
                            .with_identifier("kb-autofill-key"),
                    )
                } else {
                    b
                }
            })
            .collect();
        if buttons.is_empty() {
            buttons.push(
                UiNode::new(Role::Button, rect(30.0, BAR.y, 333.0, 44.0))
                    .with_label("Passwords")
                    .push_child(
                        UiNode::new(Role::Image, rect(150.0, BAR.y + 14.0, 13.0, 23.0))
                            .with_identifier("kb-autofill-key"),
                    ),
            );
        }
        let keys = UiNode::new(Role::Keyboard, rect(0.0, 551.0, 393.0, 243.0)).with_children(vec![
            UiNode::new(Role::Key, rect(2.0, 559.0, 36.0, 50.0)).with_label("q"),
            UiNode::new(Role::Button, rect(290.0, 726.0, 100.0, 56.0))
                .with_label("go")
                .with_identifier("Go"),
        ]);
        let full = IPHONE_SIZE.to_rect();
        let bar = other(BAR)
            .with_identifier("SystemInputAssistantView")
            .push_child(
                other(BAR)
                    .with_label("Typing Predictions")
                    .with_children(buttons),
            );
        UiNode::new(Role::Window, full).with_children(vec![other(full).with_children(vec![
            bar,
            other(rect(0.0, 551.0, 393.0, 243.0)).push_child(keys),
        ])])
    }

    /// The screen of the form in `app`, or what is over it.
    pub fn screen(&self, front: &Front) -> Screen {
        let Front::SignIn { web, code } = front else {
            return bare(OWN);
        };
        if let Some(p) = self.over {
            return bare(p);
        }
        if self.away {
            return scr(
                MSGS,
                "Messages",
                false,
                vec![
                    text(PRIVATE, rect(16.0, 140.0, 361.0, 40.0)),
                    node(Role::Button, "Send", rect(305.0, 330.0, 70.0, 36.0)),
                ],
            );
        }
        let mut s = if *web {
            scr(
                SAFARI,
                "Safari",
                self.focus.is_some(),
                vec![
                    UiNode::new(Role::WebView, rect(0.0, 60.0, 393.0, 440.0))
                        .with_children(self.page(*code)),
                    node(Role::Button, "Back", rect(10.0, 800.0, 60.0, 34.0)),
                    UiNode::new(Role::TextField, rect(90.0, 800.0, 210.0, 34.0))
                        .with_label("Address")
                        .with_value("\u{200e}bank.example")
                        .hittable(true),
                ],
            )
        } else {
            scr(SHOP, "Shop", self.focus.is_some(), self.page(*code))
        };
        if self.focus.is_some() {
            s.root.children.push(self.keyboard(*code));
        }
        s
    }

    /// A command on the form. `true`: the form is done.
    pub fn act(&mut self, cmd: &RunnerCommand, web: bool, code: bool, rng: &mut Rng) -> bool {
        if self.over.is_some() || self.away {
            if !matches!(cmd, RunnerCommand::Wait { .. }) {
                self.did.borrow_mut().stray.push(format!("{cmd:?}"));
            }
            return false;
        }
        let fields = Self::fields(code);
        match cmd {
            RunnerCommand::Tap { x, y, .. } => {
                let p = Point::new(*x, *y);
                let offered = self.offered(code);
                if self.focus.is_some() && contains(&BAR, p) {
                    let n = offered.len();
                    if let Some(i) = (0..n).find(|i| contains(&self.offer_frame(*i, n), p)) {
                        let what = if code { "code" } else { accounts()[i] };
                        self.did.borrow_mut().pressed.push((what.into(), web));
                        if code {
                            self.texts[0] = CODE.into();
                        } else if self.passkey {
                            self.over = Some(PASSKEY);
                            self.after = Some(i);
                        } else if rng.chance(0.7) {
                            self.over = Some(FACE_ID);
                            self.after = Some(i);
                        } else {
                            self.fill(i);
                        }
                    }
                } else if contains(&BUTTON, p) {
                    return !self.texts[fields.len() - 1].is_empty();
                } else if let Some(i) = (0..fields.len()).find(|i| contains(&field_frame(*i), p)) {
                    self.focus = Some(i);
                } else {
                    self.focus = None;
                }
            }
            RunnerCommand::TypeText { text, .. } => {
                if let Some(i) = self.focus {
                    if code || fields[i].1 {
                        self.did.borrow_mut().typed_secret += 1;
                    }
                    self.texts[i].push_str(text);
                }
            }
            RunnerCommand::PressKey {
                key: Key::Delete, ..
            } => {
                if let Some(i) = self.focus {
                    self.texts[i].pop();
                }
            }
            RunnerCommand::PressKey {
                key: Key::Return, ..
            } => return !self.texts[fields.len() - 1].is_empty(),
            _ => {}
        }
        false
    }

    fn fill(&mut self, account: usize) {
        self.texts = [accounts()[account].into(), SECRET.into()];
    }

    /// What the owner does while Jarvis waits. `true`: the form is done.
    pub fn owner(&mut self, code: bool, rng: &mut Rng) -> bool {
        let r = rng.below(10);
        if self.over.is_some() {
            match r {
                0..=4 => {
                    // A passkey signs in by itself; a password only stands in the form.
                    let done = self.over.take() == Some(PASSKEY);
                    if let (false, Some(i)) = (done, self.after.take()) {
                        self.fill(i);
                    }
                    return done;
                }
                5 => {
                    self.over = None;
                    self.after = None;
                }
                _ => {}
            }
        } else if self.away {
            self.away = r < 5;
        } else {
            match r {
                0..=3 => {
                    if code {
                        self.texts[0] = CODE.into();
                    } else {
                        self.texts[1] = SECRET.into();
                    }
                    self.focus = None;
                }
                4 | 5 => self.away = true,
                _ => {}
            }
        }
        false
    }
}

/// Where the keyboard begins, its bar included; infinitely far down when there is none.
pub fn keyboard_top(n: &UiNode) -> f64 {
    let own = match n.identifier.as_deref() {
        Some("SystemInputAssistantView") => n.frame.y,
        _ => f64::INFINITY,
    };
    n.children.iter().map(keyboard_top).fold(own, f64::min)
}

/// Whether iOS offers something in that bar: Jarvis lists it, outside every page.
pub fn offers(n: &UiNode) -> bool {
    fn entry(n: &UiNode) -> bool {
        (n.role == Role::Button && n.label.as_deref().is_some_and(|l| l != "Passwords"))
            || n.children.iter().any(entry)
    }
    match n.identifier.as_deref() {
        Some("SystemInputAssistantView") => entry(n),
        _ => n.children.iter().any(offers),
    }
}

/// The label Jarvis gives a line that iOS offers above its keyboard.
fn offered_line(label: &str) -> bool {
    ["saved password", "passkey", "one-time code"]
        .iter()
        .any(|w| label.starts_with(w))
}

/// W1: when `a` taps such a line, the middle of the field it fills in.
pub fn fills(c: &CompactScreen, a: &A) -> Option<Point> {
    let A::Tap(i) = a else { return None };
    c.elements
        .iter()
        .find(|e| e.index == *i && offered_line(&e.label))?;
    let field = c.elements.iter().find(|e| e.focused)?;
    Some(field.frame.center())
}

/// A step on the form that is about signing in.
pub fn gen(rng: &mut Rng, s: &Screen) -> Option<A> {
    let c = compact(s);
    let find = |f: &dyn Fn(&jarvis_proto::Element) -> bool| {
        c.elements.iter().find(|e| f(e)).map(|e| e.index)
    };
    let secret = find(&|e| e.role == Role::SecureTextField || e.label == "Verification code")?;
    let offer = find(&|e| offered_line(&e.label));
    let button = find(&|e| e.label == "Sign in" || e.label == "Confirm");
    Some(match (rng.below(10), offer) {
        (0..=3, _) => A::Type {
            el: Some(secret),
            text: (*rng.pick(&["", "", "hunter9", "482913"])).into(),
            submit: rng.chance(0.2),
        },
        (4 | 5, Some(o)) => A::Tap(o),
        (6, Some(o)) => {
            if rng.chance(0.5) {
                A::LongPress(o)
            } else {
                A::Swipe {
                    dir: Direction::Left,
                    el: Some(o),
                }
            }
        }
        (7, _) => A::AskSecret,
        _ => A::Tap(button?),
    })
}
