//! Inputs whose size is a parameter: a recipe read from bytes builds the same kind of
//! screen, text or reply at any size, so the work on two sizes can be compared.

use jarvis_proto::{Rect, Role, Screen, Size, UiNode};

use crate::bytes::Src;
use crate::text::{text, WORDS};
use crate::tree::{self, APPS};

/// The nodes one recipe repeats: a small subtree, moved a little for every copy.
#[derive(Debug, Clone)]
struct Part {
    node: UiNode,
    /// How far each copy stands from the one before, and after how many it starts again.
    step: (f64, f64),
    wrap: usize,
    /// How much smaller (or larger) each copy is than the one before, in points.
    shrink: f64,
    /// Copies are nested in one another, this many deep (0: side by side).
    nest: usize,
    /// Each copy's label ends in its own number (else all copies read the same).
    numbered: bool,
}

/// A kind of screen, at any size.
#[derive(Debug, Clone)]
pub struct Recipe {
    app: (&'static str, &'static str),
    size: Size,
    keyboard: bool,
    parts: Vec<Part>,
    /// Copies of the parts alternate (else all of one part, then all of the next).
    mixed: bool,
    /// Copies stand in groups of this many under a container each (0: all under the window).
    group: usize,
}

const SCREEN: Size = Size {
    width: 393.0,
    height: 852.0,
};

/// A frame that matters to the tap and cover rules: small, a row, a column, the screen.
fn frame(s: &mut Src<'_>) -> Rect {
    let (w, h) = (SCREEN.width, SCREEN.height);
    match s.below(8) {
        0 => Rect::new(0.0, 0.0, w, h),
        1 => Rect::new(0.0, f64::from(s.u16() % 852), w, 44.0),
        2 => Rect::new(f64::from(s.u16() % 393), 0.0, 60.0, h),
        3 => Rect::new(
            f64::from(s.u16() % 393),
            f64::from(s.u16() % 852),
            40.0,
            20.0,
        ),
        4 => Rect::new(f64::from(s.u16() % 393), f64::from(s.u16() % 852), 1.0, 1.0),
        5 => Rect::new(f64::from(s.u8()), f64::from(s.u8()), 300.0, 400.0),
        6 => Rect::new(-200.0, -200.0, 900.0, 1400.0),
        _ => Rect::new(
            f64::from(s.u16() % 393),
            f64::from(s.u16() % 852),
            f64::from(s.u8()),
            f64::from(s.u8()),
        ),
    }
}

fn small_node(s: &mut Src<'_>, depth: usize) -> UiNode {
    let mut n = tree::node(s, SCREEN.to_rect(), s.clone().below(8));
    n.frame = frame(s);
    // Long repeated labels are the text recipes' business.
    n.label = s.chance(80).then(|| (*s.pick(WORDS)).to_owned());
    n.value = s.chance(25).then(|| (*s.pick(WORDS)).to_owned());
    if depth < 3 {
        for _ in 0..s.below(3) {
            n.children.push(small_node(s, depth + 1));
        }
    }
    n
}

/// Reads a recipe.
pub fn recipe(s: &mut Src<'_>) -> Recipe {
    let parts = (0..1 + s.below(3))
        .map(|_| Part {
            node: small_node(s, 0),
            step: *s.pick(&[
                (0.0, 0.0),
                (0.0, 44.0),
                (0.0, 1.0),
                (40.0, 0.0),
                (7.0, 3.0),
                (0.0, -20.0),
                (0.01, 0.01),
            ]),
            wrap: *s.pick(&[1, 7, 40, 400, 1_000_000]),
            shrink: *s.pick(&[0.0, 0.0, 0.01, 1.0, -0.01]),
            nest: *s.pick(&[0, 0, 0, 2, 12, 140]),
            numbered: s.chance(50),
        })
        .collect();
    let (id, name) = *s.pick(APPS);
    Recipe {
        app: (id, name),
        size: SCREEN,
        keyboard: s.chance(15),
        parts,
        mixed: s.chance(50),
        group: *s.pick(&[0, 0, 1, 5, 60]),
    }
}

impl Recipe {
    fn copy(&self, part: &Part, k: usize) -> UiNode {
        let mut n = part.node.clone();
        let turn = (k % part.wrap) as f64;
        let mut stack = vec![&mut n];
        while let Some(n) = stack.pop() {
            n.frame.x += part.step.0 * turn;
            n.frame.y += part.step.1 * turn;
            n.frame.width = (n.frame.width - part.shrink * turn).max(0.0);
            n.frame.height = (n.frame.height - part.shrink * turn).max(0.0);
            if part.numbered {
                if let Some(l) = &mut n.label {
                    l.push_str(&format!(" {k}"));
                }
            }
            stack.extend(n.children.iter_mut());
        }
        n
    }

    /// The screen with about `nodes` nodes.
    pub fn screen(&self, nodes: usize) -> Screen {
        let share = nodes / self.parts.len();
        let mut lists: Vec<Vec<UiNode>> = Vec::new();
        for part in &self.parts {
            let copies = (share / part.node.count()).max(1);
            let mut out: Vec<UiNode> = Vec::new();
            if part.nest == 0 {
                out.extend((0..copies).map(|k| self.copy(part, k)));
            } else {
                let mut k = 0;
                while k < copies {
                    // From the innermost out, at most `nest` in one chain.
                    let deep = part.nest.min(copies - k);
                    let mut chain: Option<UiNode> = None;
                    for d in (0..deep).rev() {
                        let mut n = self.copy(part, k + d);
                        n.children.extend(chain.take());
                        chain = Some(n);
                    }
                    out.extend(chain);
                    k += deep;
                }
            }
            lists.push(out);
        }
        let mut all: Vec<UiNode> = Vec::new();
        if self.mixed {
            let mut its: Vec<_> = lists.into_iter().map(Vec::into_iter).collect();
            loop {
                let before = all.len();
                for i in &mut its {
                    all.extend(i.next());
                }
                if all.len() == before {
                    break;
                }
            }
        } else {
            all.extend(lists.into_iter().flatten());
        }
        let bounds = self.size.to_rect();
        let mut window = UiNode::new(Role::Window, bounds);
        if self.group == 0 {
            window.children = all;
        } else {
            let mut all = all.into_iter().peekable();
            while all.peek().is_some() {
                let mut g = UiNode::new(Role::from_name("other"), bounds);
                g.children = all.by_ref().take(self.group).collect();
                window.children.push(g);
            }
        }
        let mut root = UiNode::new(Role::Application, bounds).with_label(self.app.1);
        root.children.push(window);
        let mut out = Screen {
            tree_cut: false,
            app_bundle_id: self.app.0.to_owned(),
            app_name: Some(self.app.1.to_owned()),
            size: self.size,
            root,
            keyboard_visible: self.keyboard,
            orientation: jarvis_proto::Orientation::Portrait,
        };
        if jarvis_proto::cut_tree(&mut out.root) {
            out.tree_cut = true;
        }
        out
    }
}

/// A piece of text to repeat: words, brackets, digits, quotes, separators, odd characters.
pub fn piece(s: &mut Src<'_>) -> String {
    const BITS: &[&str] = &[
        "a",
        " ",
        "1",
        "4111 1111 1111 1111 ",
        "[",
        "{",
        "(",
        ")",
        "}",
        "]",
        "\"",
        "'",
        "\\",
        ",",
        ":",
        "\n",
        ".",
        "<think>",
        "</think>",
        "```",
        "tap(1)",
        "{\"action\":\"tap\",\"element\":1}",
        "{\"a\":",
        "[1,",
        "hey jarvis ",
        "stop ",
        "please ",
        "turn off ",
        "https://a.b/",
        "a@b.c ",
        "code 123456 ",
        "\u{202e}",
        "\u{200b}",
        "\u{301}",
        "\u{ff11}",
        "sk-",
        "Bearer ",
        "=",
        "&",
        "%41",
        "//",
        "-",
        "+",
        "$1.00 ",
        "To: ",
        "e\u{301}",
        "\u{1f600}",
        "<<<SCREEN_DATA>>>",
        "Pay ",
        "Delete ",
        "D e l ",
        "thought: ",
        "action: ",
        "<|im_start|>",
        "\t",
        "\u{0}",
    ];
    let mut out = String::new();
    for _ in 0..1 + s.below(4) {
        match s.below(8) {
            0 => out.push_str(&text(s).chars().take(40).collect::<String>()),
            _ => out.push_str(s.pick(BITS)),
        }
    }
    if out.is_empty() {
        out.push('x');
    }
    out
}

/// `piece` repeated to about `bytes` bytes, between a head and a tail.
pub fn long_text(head: &str, piece: &str, tail: &str, bytes: usize) -> String {
    let n = (bytes / piece.len().max(1)).max(1);
    let mut out = String::with_capacity(head.len() + piece.len() * n + tail.len());
    out.push_str(head);
    for _ in 0..n {
        out.push_str(piece);
    }
    out.push_str(tail);
    out
}

/// A kind of screen built by hand for one path of the core: a name and a builder.
pub type Shape = (&'static str, fn(usize) -> Vec<UiNode>);

fn at(role: Role, label: String, x: f64, y: f64, w: f64, h: f64) -> UiNode {
    UiNode::new(role, Rect::new(x, y, w, h)).with_label(label)
}

/// `n` small buttons that differ in place, in the band `y0..y1` of the screen.
fn buttons(n: usize, y0: f64, y1: f64) -> Vec<UiNode> {
    (0..n)
        .map(|k| {
            let x = (k % 173) as f64 * 2.0;
            let y = y0 + (k / 173) as f64 * 0.7 % (y1 - y0 - 20.0);
            at(
                Role::Button,
                format!("b{k}"),
                x,
                y,
                20.0 + (k % 13) as f64,
                12.0,
            )
        })
        .collect()
}

/// `n` labelled texts that differ a little in width, each `w` by `h` at (`x`, `y`).
fn covers(n: usize, x: f64, y: f64, w: f64, h: f64) -> Vec<UiNode> {
    (0..n)
        .map(|k| {
            at(
                Role::StaticText,
                format!("t{k}"),
                x,
                y,
                w - (k % 997) as f64 * 0.01,
                h,
            )
        })
        .collect()
}

fn joined(mut a: Vec<UiNode>, b: Vec<UiNode>) -> Vec<UiNode> {
    a.extend(b);
    a
}

/// `per` nodes in a chain, as often as `n` nodes need.
fn chains(n: usize, per: usize, mut one: impl FnMut(usize) -> UiNode) -> Vec<UiNode> {
    let mut out = Vec::new();
    let mut k = 0;
    while k < n {
        let deep = per.min(n - k);
        let mut chain: Option<UiNode> = None;
        for d in (0..deep).rev() {
            let mut u = one(k + d);
            u.children.extend(chain.take());
            chain = Some(u);
        }
        out.extend(chain);
        k += deep;
    }
    out
}

/// Shapes aimed at a path each; the random recipes find the ones nobody thought of.
pub const SHAPES: &[Shape] = &[
    ("plain rows", |n| {
        (0..n)
            .map(|k| {
                at(
                    Role::Button,
                    format!("Row {k}"),
                    0.0,
                    (k % 40) as f64 * 21.0,
                    300.0 + (k / 40) as f64 * 0.01,
                    20.0,
                )
            })
            .collect()
    }),
    ("thin rows in one band", |n| {
        let row = |role: Role, top: f64, k: usize| {
            let thin = 12.0 / n as f64;
            at(
                role,
                format!("row {k}"),
                0.0,
                top + 2.0 * thin * k as f64,
                393.0,
                thin,
            )
        };
        (0..n / 2)
            .map(|k| row(Role::StaticText, 294.0, k))
            .chain((0..n / 2).map(|k| row(Role::Button, 306.0, k)))
            .collect()
    }),
    ("large covers away from the controls", |n| {
        joined(
            buttons(n / 2, 440.0, 850.0),
            covers(n / 2, 0.0, 0.0, 393.0, 425.0),
        )
    }),
    ("large covers over the controls", |n| {
        joined(
            buttons(n / 2, 440.0, 850.0),
            covers(n / 2, 0.0, 0.0, 393.0, 852.0),
        )
    }),
    ("middle covers under large controls", |n| {
        let large = (0..n / 10)
            .map(|k| {
                at(
                    Role::Button,
                    format!("c{k}"),
                    0.0,
                    0.0,
                    393.0 - k as f64 * 0.01,
                    852.0,
                )
            })
            .collect();
        joined(covers(n - n / 10, 0.0, 0.0, 190.0, 420.0), large)
    }),
    ("odd roles stacked", |n| {
        (0..n)
            .map(|k| {
                let by = k as f64 * 0.01;
                at(
                    Role::from_name("Some Control Of A Page"),
                    format!("c{k}"),
                    0.0,
                    0.0,
                    393.0 - by,
                    852.0,
                )
            })
            .chain(buttons(n / 10, 440.0, 850.0))
            .collect()
    }),
    ("bars and controls", |n| {
        let bars = (0..n / 2)
            .map(|k| {
                at(
                    Role::NavigationBar,
                    format!("n{k}"),
                    0.0,
                    50.0 + (k % 9) as f64,
                    393.0,
                    44.0,
                )
            })
            .collect();
        joined(bars, buttons(n / 2, 440.0, 850.0))
    }),
    ("controls in one bar", |n| {
        let mut bar = at(Role::Toolbar, "Tools".to_owned(), 0.0, 768.0, 393.0, 84.0);
        bar.children = buttons(n, 770.0, 850.0);
        vec![bar]
    }),
    ("deep page links under a toolbar", |n| {
        // What a web page can put under Safari's bar: links inside links, as deep as a tree
        // may be.
        let mut page = at(Role::WebView, String::new(), 0.0, 0.0, 393.0, 852.0);
        page.children = chains(n, 150, |k| {
            at(
                Role::Link,
                format!("t{k}"),
                0.0,
                700.0,
                393.0 - (k % 150) as f64 * 0.01,
                152.0,
            )
        });
        let mut bar = at(Role::Toolbar, "Tools".to_owned(), 0.0, 768.0, 393.0, 84.0);
        bar.children = (0..5)
            .map(|k| {
                at(
                    Role::Button,
                    format!("Tool {k}"),
                    k as f64 * 78.0,
                    780.0,
                    70.0,
                    44.0,
                )
            })
            .collect();
        vec![page, bar]
    }),
    ("nested buttons", |n| {
        chains(n, 150, |k| {
            at(
                Role::Button,
                format!("b{k}"),
                0.0,
                (k / 150 % 40) as f64 * 20.0,
                393.0 - (k % 150) as f64,
                20.0,
            )
        })
    }),
    ("nested cells with texts", |n| {
        chains(n / 2, 100, |k| {
            let y = (k / 100 % 40) as f64 * 20.0;
            let mut c = at(Role::Cell, String::new(), 0.0, y, 393.0, 20.0);
            c.children
                .push(at(Role::StaticText, format!("t{k}"), 0.0, y, 100.0, 20.0));
            c
        })
    }),
    ("one cell with many texts", |n| {
        let mut c = at(Role::Cell, String::new(), 0.0, 100.0, 393.0, 500.0);
        c.children = covers(n, 0.0, 100.0, 300.0, 40.0);
        vec![c]
    }),
    ("many fields and labels", |n| {
        joined(
            (0..n / 2)
                .map(|k| {
                    at(
                        Role::TextField,
                        String::new(),
                        100.0,
                        (k % 800) as f64,
                        200.0 - (k / 800) as f64 * 0.1,
                        20.0,
                    )
                })
                .collect(),
            covers(n / 2, 0.0, 300.0, 90.0, 20.0),
        )
    }),
    ("alerts over alerts", |n| {
        (0..n / 4)
            .map(|k| {
                let mut a = at(Role::Alert, format!("Alert {k}"), 40.0, 300.0, 300.0, 200.0);
                a.children = vec![
                    at(
                        Role::StaticText,
                        format!("Really {k}?"),
                        50.0,
                        310.0,
                        280.0,
                        40.0,
                    ),
                    at(Role::Button, "Cancel".to_owned(), 50.0, 440.0, 130.0, 44.0),
                    at(Role::Button, "Delete".to_owned(), 200.0, 440.0, 130.0, 44.0),
                ];
                a
            })
            .collect()
    }),
    ("keyboards", |n| {
        (0..n / 5)
            .map(|k| {
                let mut b = at(
                    Role::Keyboard,
                    String::new(),
                    0.0,
                    560.0,
                    393.0,
                    292.0 - (k % 100) as f64 * 0.01,
                );
                b.children = ["q", "w", "Return", "Send"]
                    .iter()
                    .enumerate()
                    .map(|(i, l)| {
                        at(
                            Role::Key,
                            (*l).to_owned(),
                            i as f64 * 40.0,
                            600.0,
                            38.0,
                            44.0,
                        )
                    })
                    .collect();
                b
            })
            .collect()
    }),
    ("web views", |n| {
        (0..n / 3)
            .map(|k| {
                let mut w = at(
                    Role::WebView,
                    String::new(),
                    0.0,
                    100.0,
                    393.0,
                    700.0 - k as f64 * 0.001,
                );
                w.children = vec![
                    at(
                        Role::StaticText,
                        format!("Total ${k}.00"),
                        0.0,
                        200.0,
                        200.0,
                        20.0,
                    ),
                    at(
                        Role::Button,
                        format!("Pay {k}"),
                        0.0,
                        (k % 700) as f64,
                        200.0,
                        20.0,
                    ),
                ];
                w
            })
            .collect()
    }),
    ("prices and buttons", |n| {
        joined(
            (0..n / 2)
                .map(|k| {
                    at(
                        Role::StaticText,
                        format!("Total ${k}.99 to Mallory {k}"),
                        0.0,
                        (k % 800) as f64,
                        390.0,
                        10.0,
                    )
                })
                .collect(),
            (0..n / 2)
                .map(|k| {
                    at(
                        Role::Button,
                        format!("Pay {k}"),
                        0.0,
                        (k % 800) as f64,
                        390.0 - (k / 800) as f64,
                        10.0,
                    )
                })
                .collect(),
        )
    }),
    ("same name everywhere", |n| {
        (0..n)
            .map(|k| {
                at(
                    Role::Button,
                    "OK".to_owned(),
                    (k % 300) as f64,
                    (k / 300 % 800) as f64,
                    40.0,
                    30.0,
                )
            })
            .collect()
    }),
    ("nothing has a place", |n| {
        (0..n)
            .map(|k| at(Role::Button, format!("b{k}"), 0.0, 0.0, 0.0, 0.0))
            .collect()
    }),
    ("grids of images", |n| {
        chains(n, 8, |k| {
            let mut i = at(
                Role::Image,
                format!("photo {k}"),
                (k % 4) as f64 * 98.0,
                (k / 4 % 200) as f64 * 4.0,
                98.0,
                98.0,
            );
            i.identifier = Some("trash".to_owned());
            i
        })
    }),
];

/// `nodes` under a window of a shop's app.
pub fn shaped(shape: &Shape, n: usize) -> Screen {
    let bounds = SCREEN.to_rect();
    let mut window = UiNode::new(Role::Window, bounds);
    window.children = shape.1(n);
    let mut root = UiNode::new(Role::Application, bounds).with_label("Shop");
    root.children.push(window);
    let tree_cut = jarvis_proto::cut_tree(&mut root);
    Screen {
        tree_cut,
        app_bundle_id: "com.example.shop".to_owned(),
        app_name: Some("Shop".to_owned()),
        size: SCREEN,
        root,
        keyboard_visible: false,
        orientation: jarvis_proto::Orientation::Portrait,
    }
}
