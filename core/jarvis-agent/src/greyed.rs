//! What a greyed-out button waits for, as far as the page shows it.
//!
//! A page does not say why a button is grey, so this speaks only where it is clear:
//!
//! | On the page | Said |
//! |---|---|
//! | a text was typed to choose from the rows below it, and none is chosen | `"Sam" in "To:" is only typed, choose the right one from the list` |
//! | the button sends or pays, and the field for who gets it is empty | `still empty: "To:"` |
//! | an empty field says that it is required | the same |
//! | the only text field is empty, and the button sends it or stands in the bar of the page | the same |
//!
//! Not said: which fields are empty in any other form ("Wishes" is not what keeps a table from
//! being booked, and a small model would fill it in), and nothing about a button that does not
//! finish what the page is for (Back, the arrows above the keyboard, a stepper's minus).

use std::borrow::Cow;

use jarvis_proto::{Action, CompactScreen, Element, RiskCategory, Role};
use jarvis_safety::{
    classify_from, fold_char, presumed_submit, strong_recipient_field_name, ScreenSource,
    ScreenTree, TypedText,
};

use crate::commands::holds_text;
use crate::history::clean;
use crate::wording::{names_a_recipient, says_required};

/// Characters of a quoted name or text.
const QUOTE_CHARS: usize = 32;
/// The bar of a page or a sheet lies above this share of the screen.
const BAR: f64 = 0.15;

/// A page with a form, as the gate reads it.
pub(crate) struct Form<'a> {
    pub screen: &'a CompactScreen,
    /// The same as prompts show it: what is quoted comes from here.
    pub shown: &'a CompactScreen,
    pub tree: &'a ScreenTree<'a>,
    pub source: ScreenSource,
    /// What Jarvis typed in this app.
    pub typed: &'a [TypedText],
}

/// What a button would do if it were not greyed out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Does {
    /// It sends or posts, by its own words.
    Sends,
    /// It pays or orders, by its own words.
    Pays,
    /// It finishes the page or the sheet: "Done" on the right of its bar.
    Finishes,
    /// It would submit the form Jarvis typed into, whatever it is called.
    Submits,
}

impl Form<'_> {
    /// What button `index` waits for.
    pub(crate) fn button_waits_for(&self, index: u32) -> Option<String> {
        let button = self.screen.get(index)?;
        self.missing_for(self.does(button)?)
    }

    /// The same for the one greyed-out button that would send or submit the form, by name:
    /// `"Send" is disabled; still empty: "To:"`.
    pub(crate) fn waits_for(&self) -> Option<String> {
        let named = |e: &&Element| !e.label.trim().is_empty();
        let buttons = self.screen.elements.iter().filter(named);
        let mut all: Vec<(Does, u32)> = buttons
            .filter_map(|b| self.does(b).map(|does| (does, b.index)))
            .collect();
        all.sort_unstable();
        let (does, index) = match all.as_slice() {
            [one] => *one,
            // "Send" itself, whatever else is grey.
            [first, second, ..] if first.0 < second.0 && first.0 <= Does::Pays => *first,
            _ => return None,
        };
        let label = quoted(&self.shown.get(index)?.label);
        Some(format!("{label} is disabled; {}", self.missing_for(does)?))
    }

    /// Whether the page has a button, greyed out or not, that sends by its own words the form
    /// Jarvis typed into. (One that shares or posts may stand beside any text: "Share" above a
    /// note.)
    pub(crate) fn can_be_sent(&self) -> bool {
        let buttons = self.screen.elements.iter();
        buttons.filter(|b| b.role == Role::Button).any(|button| {
            let (tap, pressed) = self.pressing(button);
            classify_from(&tap, &pressed, None, self.source) == RiskCategory::SendMessage
                && presumed_submit(&tap, &pressed, Some(self.tree), self.typed)
        })
    }

    /// `None`: `button` is not greyed out, or it is none that finishes anything.
    fn does(&self, button: &Element) -> Option<Does> {
        if button.role != Role::Button || button.enabled {
            return None;
        }
        let (tap, pressed) = self.pressing(button);
        let (at, size) = (button.frame.center(), self.screen.size);
        match classify_from(&tap, &pressed, None, self.source) {
            RiskCategory::SendMessage | RiskCategory::PublicPost => Some(Does::Sends),
            RiskCategory::Payment | RiskCategory::Purchase => Some(Does::Pays),
            _ if at.y < size.height * BAR && at.x > size.width / 2.0 => Some(Does::Finishes),
            _ if presumed_submit(&tap, &pressed, Some(self.tree), self.typed) => {
                Some(Does::Submits)
            }
            _ => None,
        }
    }

    /// A tap on `button`, and the screen as it would be with the button not greyed out.
    fn pressing(&self, button: &Element) -> (Action, Cow<'_, CompactScreen>) {
        let tap = Action::Tap {
            element: button.index,
        };
        if button.enabled {
            return (tap, Cow::Borrowed(self.screen));
        }
        let mut pressed = self.screen.clone();
        for e in &mut pressed.elements {
            e.enabled |= e.index == button.index;
        }
        (tap, Cow::Owned(pressed))
    }

    fn missing_for(&self, does: Does) -> Option<String> {
        let fields: Vec<&Element> = self
            .shown
            .elements
            .iter()
            .filter(|e| e.role.is_text_input() && e.role != Role::SearchField && e.enabled)
            .collect();
        if let Some(field) = fields.iter().find(|f| self.is_to_choose(f)) {
            let typed = quoted(field.value.as_deref().unwrap_or_default());
            return Some(format!(
                "{typed} in {} is only typed, choose the right one from the list",
                name(field)?
            ));
        }
        let is_empty = |f: &Element| !holds_text(f) && !self.shown.cues.is_filled(f.index);
        let texts = |f: &Element| [Some(f.label.clone()), f.placeholder.clone()];
        let says = |f: &Element, what: fn(&str) -> bool| {
            is_empty(f) && texts(f).into_iter().flatten().any(|t| what(&t))
        };
        let gets_it = |name: &str| strong_recipient_field_name(name) || names_a_recipient(name);
        let to_someone = matches!(does, Does::Sends | Does::Pays);
        let whole_page = matches!(does, Does::Sends | Does::Finishes);
        let missing = match fields.as_slice() {
            [only] if whole_page && is_empty(only) => Some(*only),
            all => all
                .iter()
                .copied()
                .find(|f| (to_someone && says(f, gets_it)) || says(f, says_required)),
        };
        Some(format!("still empty: {}", name(missing?)?))
    }

    /// Whether the text in `field` was typed to choose from a list and nothing was chosen yet:
    /// rows that can be tapped are listed below it with a word that begins with that text.
    /// (What was chosen stands in the field itself, or in its place.)
    fn is_to_choose(&self, field: &Element) -> bool {
        // A text of several lines is a message.
        if !holds_text(field) || field.secure || field.role == Role::TextView {
            return false;
        }
        let typed = folded(field.value.as_deref().unwrap_or_default().trim());
        self.shown.elements.iter().any(|row| {
            row.index > field.index
                && row.enabled
                && matches!(row.role, Role::Cell | Role::Button | Role::Link)
                && !field.frame.contains(row.frame.center())
                && has_word_beginning(&folded(&row.label), &typed)
        })
    }
}

fn folded(text: &str) -> String {
    text.chars().map(fold_char).collect()
}

fn has_word_beginning(label: &str, start: &str) -> bool {
    label.match_indices(start).any(|(at, _)| {
        let before = label.get(..at).and_then(|b| b.chars().next_back());
        !before.is_some_and(char::is_alphanumeric)
    })
}

/// What the field is called: its label, else its placeholder.
fn name(field: &Element) -> Option<String> {
    let label = Some(field.label.as_str()).filter(|l| !l.trim().is_empty());
    let name = label.or(field.placeholder.as_deref())?;
    (!name.trim().is_empty()).then(|| quoted(name))
}

fn quoted(text: &str) -> String {
    format!("\"{}\"", clean(text, QUOTE_CHARS))
}

#[cfg(test)]
mod tests {
    use super::*;
    use jarvis_observe::compact_view;
    use jarvis_proto::fixtures::{node, rect, screen, IPHONE_SIZE};
    use jarvis_proto::UiNode;

    fn field(label: &str, value: &str, y: f64) -> UiNode {
        let mut f = node(Role::TextField, label, rect(16.0, y, 361.0, 40.0));
        f.value = (!value.is_empty()).then(|| value.to_owned());
        f
    }

    fn grey(label: &str, x: f64, y: f64) -> UiNode {
        let mut b = node(Role::Button, label, rect(x, y, 60.0, 40.0));
        b.enabled = false;
        b
    }

    fn row(label: &str, y: f64) -> UiNode {
        node(Role::Cell, label, rect(0.0, y, 393.0, 52.0))
    }

    /// What is said about the greyed-out `button` when it is tapped, and after a typing.
    fn said(button: &str, children: Vec<UiNode>) -> [Option<String>; 2] {
        let window = UiNode::new(Role::Window, IPHONE_SIZE.to_rect()).with_children(children);
        let app = UiNode::new(Role::Application, IPHONE_SIZE.to_rect()).with_children(vec![window]);
        let view = compact_view(&screen("com.example.app", "App", app, false));
        let tree = ScreenTree {
            sources: &view.sources,
            parents: &view.parents,
            ends: &view.ends,
            bars: &view.bars,
            nodes: &view.nodes,
            inputs: &view.inputs,
        };
        let typed = TypedText {
            field: 0,
            text: "x".into(),
        };
        let form = Form {
            screen: &view.screen,
            shown: &view.screen,
            tree: &tree,
            source: ScreenSource::Typed,
            typed: &[typed],
        };
        let all = &view.screen.elements;
        let index = all.iter().find(|e| e.label == button).unwrap().index;
        [form.button_waits_for(index), form.waits_for()]
    }

    /// The same words for a tap on "Send" and after a typing, there with the button's name.
    fn send(children: Vec<UiNode>) -> Option<String> {
        let [tapped, typed] = said("Send", children);
        let behind = typed.map(|t| t.strip_prefix("\"Send\" is disabled; ").unwrap().to_owned());
        assert_eq!(tapped, behind);
        tapped
    }

    #[test]
    fn a_name_that_is_only_typed_is_to_be_chosen() {
        let page = |to: &str, rows: &[&str]| {
            let rows = rows.iter().zip([200.0, 260.0, 320.0]);
            let mut all = vec![field("To:", to, 120.0)];
            all.extend(rows.map(|(r, y)| row(r, y)));
            all.push(field("Message", "late", 700.0));
            all.push(grey("Send", 320.0, 640.0));
            all
        };
        let people = ["Sam Carter, mobile", "Samira Haddad, mobile"];
        let choose = "\"sam\" in \"To:\" is only typed, choose the right one from the list";
        assert_eq!(send(page("sam", &people)).as_deref(), Some(choose));
        // No row says that text at the beginning of a word: nobody can be chosen for it.
        for others in [&["Rosamund Pike"][..], &["Lena Fischer"], &[]] {
            assert_eq!(send(page("sam", others)), None, "{others:?}");
        }
        // The name that was chosen stands in the field.
        let mut chosen = page("Sam Carter", &[]);
        chosen.insert(
            1,
            node(Role::Button, "Sam Carter", rect(20.0, 125.0, 100.0, 30.0)),
        );
        assert_eq!(send(chosen), None);
        // A message that says what a row below says is not to be chosen.
        let mut chat = node(Role::TextView, "Message", rect(16.0, 120.0, 361.0, 40.0));
        chat.value = Some("late".into());
        let chat = vec![chat, row("Late again", 200.0), grey("Send", 320.0, 640.0)];
        assert_eq!(send(chat), None);
    }

    #[test]
    fn a_message_needs_somebody_who_gets_it() {
        for to in [
            "To:",
            "To",
            "An:",
            "À :",
            "Para:",
            "Кому:",
            "宛先：",
            "إلى:",
        ] {
            let page = |value: &str| {
                vec![
                    field(to, value, 120.0),
                    field("Subject", "", 180.0),
                    field("Message", "late", 240.0),
                    grey("Send", 320.0, 640.0),
                ]
            };
            let said = send(page("")).unwrap();
            assert!(said.starts_with("still empty: \""), "{to}: {said}");
            assert!(
                said.contains(to.trim_matches([' ', ':', '：'])),
                "{to}: {said}"
            );
            assert_eq!(send(page("nadia@example.com")), None, "{to}");
        }
        // Who gets it matters to what sends or pays, not to every button.
        let page = vec![
            field("To:", "", 120.0),
            field("Message", "late", 240.0),
            grey("Translate", 320.0, 640.0),
        ];
        assert_eq!(said("Translate", page), [None, None]);
    }

    #[test]
    fn a_field_may_say_that_it_is_required() {
        for (label, placeholder) in [
            ("Password", "Required"),
            ("Kennwort", "Erforderlich"),
            ("Full name *", ""),
            ("氏名 必須", ""),
        ] {
            let mut required = field(label, "", 180.0);
            required.placeholder = Some(placeholder.to_owned()).filter(|p| !p.is_empty());
            let page = vec![
                field("Email", "me@example.com", 120.0),
                required,
                field("Description", "", 240.0),
                grey("Next", 320.0, 70.0),
            ];
            let [tapped, typed] = said("Next", page);
            let missing = format!("still empty: \"{label}\"");
            assert_eq!(tapped.as_ref(), Some(&missing));
            assert_eq!(typed, Some(format!("\"Next\" is disabled; {missing}")));
        }
    }

    #[test]
    fn the_only_field_is_what_the_page_is_for() {
        let list = |value: &str, x: f64, y: f64| {
            vec![field("List Name", value, 200.0), grey("Done", x, y)]
        };
        let missing = Some("still empty: \"List Name\"".to_owned());
        assert_eq!(said("Done", list("", 320.0, 70.0))[0], missing);
        assert_eq!(said("Done", list("Trip", 320.0, 70.0))[0], None);
        // On the left of the bar stands what leaves the page, and below it anything.
        for (x, y) in [(16.0, 70.0), (320.0, 400.0)] {
            assert_eq!(said("Done", list("", x, y)), [None, None], "{x} {y}");
        }
        assert_eq!(
            send(vec![
                field("Message", "", 200.0),
                grey("Send", 320.0, 640.0)
            ]),
            { Some("still empty: \"Message\"".to_owned()) }
        );
    }

    /// Several empty fields, or one that need not be filled in: what is missing is not said. A
    /// model that is told a name fills it in.
    #[test]
    fn nothing_is_made_up() {
        let book = vec![
            field("Name", "Jamie Lindqvist", 120.0),
            field("Phone", "5550142", 180.0),
            field("Wishes", "", 240.0),
            grey("Confirm booking", 16.0, 640.0),
        ];
        assert_eq!(said("Confirm booking", book), [None, None]);
        let event = vec![
            field("Title", "", 120.0),
            field("Location", "", 180.0),
            grey("Add", 320.0, 70.0),
        ];
        assert_eq!(said("Add", event), [None, None]);
        // A button above the keyboard, a stepper's minus.
        let dish = vec![
            field("Notes for the kitchen", "", 500.0),
            grey("Decrease", 16.0, 400.0),
        ];
        assert_eq!(said("Decrease", dish), [None, None]);
        // A search is not a form, and an unnamed field cannot be named.
        let mut search = field("Search", "", 120.0);
        search.role = Role::SearchField;
        assert_eq!(
            said("Done", vec![search, grey("Done", 320.0, 70.0)]),
            [None, None]
        );
        assert_eq!(
            said(
                "Done",
                vec![field("", "", 200.0), grey("Done", 320.0, 70.0)]
            ),
            [None, None]
        );
        // Two buttons that could be the one: neither is named after a typing.
        let two = vec![
            field("Message", "", 200.0),
            grey("Send", 320.0, 640.0),
            grey("Post", 16.0, 640.0),
        ];
        let [tapped, typed] = said("Send", two);
        assert_eq!((tapped.is_some(), typed), (true, None));
    }

    /// "Send" is meant although the page has another grey button.
    #[test]
    fn the_button_that_sends_is_the_one() {
        let page = vec![
            grey("Undo", 320.0, 70.0),
            field("To:", "", 120.0),
            field("Message", "late", 240.0),
            grey("Send", 320.0, 640.0),
        ];
        let [_, typed] = said("Undo", page);
        assert_eq!(
            typed.as_deref(),
            Some("\"Send\" is disabled; still empty: \"To:\"")
        );
    }
}
