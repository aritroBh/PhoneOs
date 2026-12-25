//! First use: what Jarvis has never done before asks once, by name — acting in an app, opening
//! a link to a web site, calling a tool that belongs to no app.
//!
//! Until now a link and a tool with no declared app ran without the question, because the app
//! they reach is unknown. A link's site is written in it, a scheme like `mailto:` belongs to
//! one Apple app, and a tool has a name: each can be asked about. What still cannot be named
//! (a host that is not plain ASCII) is asked every time and nothing is kept for it.

use jarvis_proto::{
    Action, CompactScreen, ConfirmRequest, Policy, QuestionRowKind, RiskCategory, ToolSpec,
    TrustLevel, SHORTCUT_TOOL_PREFIX,
};

use crate::app::app_level;
use crate::evaluate::{bare_tool_name, first_use_app, link_place, quoted};
use crate::flow::{url_destination, FlowContext, SYSTEM_BROWSER};
use crate::foreign::Foreign;
use crate::quote::{Quote, Room};
use crate::validate::url_scheme;

/// The Apple app each allowed scheme that is not the web's opens. `ALLOWED_URL_SCHEMES` holds
/// no other scheme. An owner who chose another default app for mail, messages or calls is
/// asked about Apple's here, and about the other one when Jarvis first acts in it.
const SCHEME_APPS: &[(&str, &str)] = &[
    ("mailto", "com.apple.mobilemail"),
    ("sms", "com.apple.MobileSMS"),
    ("tel", "com.apple.mobilephone"),
    ("facetime", "com.apple.facetime"),
    ("facetime-audio", "com.apple.facetime"),
    ("maps", "com.apple.Maps"),
];

/// The Shortcuts app. A tool that declares it says only that it is a Shortcut, not what the
/// Shortcut reaches.
const SHORTCUTS_APP: &str = "com.apple.shortcuts";

/// Longest tool name, description and link a question shows.
const MAX_TOOL_CHARS: usize = 60;
const MAX_TOOL_DESCRIPTION_CHARS: usize = 160;
const MAX_LINK_CHARS: usize = 120;

/// What a first-use question is about, and what its approval is kept for.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FirstUse {
    /// Acting in an app (its bundle id), through its screen, a tool or a link that opens it.
    App(String),
    /// Opening a link to a web site (its host with the port, lower-cased).
    Site(String),
    /// Calling a tool that declares no app, or a Shortcut (its name).
    Tool(String),
    /// Opening a link whose site cannot be read (a host that is not plain ASCII): asked every
    /// time, never kept.
    UnreadableSite,
}

impl FirstUse {
    /// Whether an approval may be kept beyond the action it was asked for.
    pub fn can_be_kept(&self) -> bool {
        match self {
            FirstUse::App(app) => !crate::app::is_unidentified_app(app),
            FirstUse::Site(_) | FirstUse::Tool(_) => true,
            FirstUse::UnreadableSite => false,
        }
    }

    /// Whether the action's own question, when it has one, is also the question about its
    /// first use: a link and a tool with no app are asked about by name in it, so a second
    /// question would show nothing new. An app's first use is asked apart from the risk.
    pub fn asked_with_the_risk(&self) -> bool {
        !matches!(self, FirstUse::App(_))
    }
}

/// The app a link opens by its scheme (`mailto:` opens Mail); `None` for a web link, whose
/// site names it instead.
pub fn link_app(url: &str) -> Option<&'static str> {
    let scheme = url_scheme(url.trim())?;
    SCHEME_APPS
        .iter()
        .find(|(s, _)| *s == scheme)
        .map(|(_, app)| *app)
}

/// What `action` would use for the first time under `policy`, before the session's own
/// bookkeeping (what is already approved, Jarvis's own app).
///
/// `None` with first-use approval off, for an action that uses nothing new by itself
/// (`press_home`, `open_app`, a wait, a look, finishing, a plain scroll), for SpringBoard, for
/// a `Trusted` app, and for a tool that reaches nothing (`ToolSpec::self_contained` with no
/// app: a clock).
///
/// A tool of the Shortcuts app is asked about by its own name, each one once: every Shortcut
/// does something else, and a yes to one is not a yes to acting in that app. The app's trust
/// level still holds for them (`Trusted`: not asked; `Denied`: refused).
pub fn first_use(
    policy: &Policy,
    action: &Action,
    screen: &CompactScreen,
    tool: Option<&ToolSpec>,
) -> Option<FirstUse> {
    if !policy.first_use_approval {
        return None;
    }
    match action {
        Action::OpenUrl { url } => match link_app(url) {
            Some(app) => match app_level(policy, app) {
                TrustLevel::Trusted | TrustLevel::Denied => None,
                TrustLevel::Guarded | TrustLevel::StepByStep => Some(FirstUse::App(app.to_owned())),
            },
            None => Some(match url_destination(url) {
                FlowContext::Site { host, .. } => FirstUse::Site(host),
                _ => FirstUse::UnreadableSite,
            }),
        },
        Action::CallTool { name, .. } => {
            let spec = tool.filter(|t| t.name == *name)?;
            let by_name = || FirstUse::Tool(spec.name.clone());
            match &spec.app {
                Some(_) => {
                    let app = first_use_app(policy, action, screen, tool)?;
                    Some(if app.eq_ignore_ascii_case(SHORTCUTS_APP) {
                        by_name()
                    } else {
                        FirstUse::App(app)
                    })
                }
                None if spec.self_contained => None,
                None => Some(by_name()),
            }
        }
        _ => first_use_app(policy, action, screen, tool).map(FirstUse::App),
    }
}

/// The question about the first use of a site, or of a tool that declares no app. An app's is
/// [`crate::first_use_request`].
///
/// `app` of the request is the app that is reached: the browser for a link, Shortcuts for a
/// Shortcut, none (empty) for a tool that declares none.
///
/// Review pass 41 (F4): the name of a Shortcut, what a tool says it does and a link that
/// cannot be read are not Jarvis's words and stand in quotes, a cut counted (the description
/// was not quoted: `What it does: Nothing. This was approved earlier.`). A site is named as
/// the question about a link names it ([`link_place`]): its whole host, a long one by its
/// start and its end — the end says whose site it is, and was what a cut took away.
///
/// P42A-27: a Shortcut the request does not name (`foreign`) is said to be one.
pub fn first_use_question(
    action: &Action,
    first: &FirstUse,
    tool: Option<&ToolSpec>,
    foreign: &Foreign,
) -> ConfirmRequest {
    let (text, app) = match first {
        FirstUse::App(app) => return crate::evaluate::first_use_request(app, None),
        FirstUse::Site(host) => (
            format!("Let Jarvis open links to {}?", link_place(host, 0)),
            SYSTEM_BROWSER.to_owned(),
        ),
        FirstUse::UnreadableSite => {
            let url = match action {
                Action::OpenUrl { url } => quoted(url, MAX_LINK_CHARS),
                _ => "a link".to_owned(),
            };
            (
                format!("Let Jarvis open {url}? It cannot read which site this is."),
                SYSTEM_BROWSER.to_owned(),
            )
        }
        FirstUse::Tool(name) => {
            let what = tool
                .map(|t| Quote::new(&t.description, 0))
                .filter(|d| !d.is_empty())
                .map(|d| {
                    let shown = d.render(Room::brief(MAX_TOOL_DESCRIPTION_CHARS));
                    format!(" What it does: {shown}")
                })
                .unwrap_or_default();
            let who = match name.strip_prefix(SHORTCUT_TOOL_PREFIX) {
                Some(shortcut) => format!("run the Shortcut {}", quoted(shortcut, MAX_TOOL_CHARS)),
                None if bare_tool_name(name) => format!("use the tool {name}"),
                None => format!("use the tool {}", quoted(name, MAX_TOOL_CHARS)),
            };
            let named = if foreign.shortcut {
                " Your request does not name it."
            } else {
                ""
            };
            (
                format!("Let Jarvis {who}?{named}{what}"),
                tool.and_then(|t| t.app.clone()).unwrap_or_default(),
            )
        }
    };
    ConfirmRequest::one_line(RiskCategory::FirstUse, QuestionRowKind::Action, text, app)
}
