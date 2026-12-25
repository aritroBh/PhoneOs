//! What the search of the Home Screen (Spotlight) finds on the simulated phone: apps by their
//! name, and of the contents of the apps what they say can be found ([`FindDef`]).
//!
//! Not simulated: suggestions and websites from the network. They are off on this phone, as
//! an owner can switch them off in Settings > Search, so a search without a match says "No
//! Results"; with them a phone offers to search the web for the words.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

use crate::app::{Effect, FindDef};
use crate::engine::{get_path, AppRuntime};
use crate::expr::{display, eval, eval_bool, finds, render_string, Env};
use crate::ios26::{ELSEWHERE, SPOTLIGHT};
use crate::phone::HOME_APP;

/// Rows of a section before its "Show More".
const ROWS: usize = 3;
/// Apps suggested before anything is typed (`ios27/fact-spotlight-rows-01`).
const SUGGESTED: usize = 4;

/// How a section of the results is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// App icons in a row: the suggestions before anything is typed.
    Icons,
    /// One app icon in a row of its own: the top hit.
    TopHit,
    /// Rows of text.
    Rows,
}

/// A section of the results.
#[derive(Debug, Clone, PartialEq)]
pub struct Section {
    /// Its title.
    pub title: String,
    /// How it is drawn.
    pub look: Look,
    /// Its rows, best first.
    pub rows: Vec<Found>,
    /// It has more rows than it shows.
    pub more: bool,
}

/// One result.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    /// The first line: an app's name, a person, a title.
    pub label: String,
    /// The second line, if it has one.
    pub subtitle: String,
    /// What a tap does.
    pub open: Effect,
    /// The scope `open` runs in.
    pub scope: Value,
}

fn app_row(name: &str, app: &str) -> Found {
    Found {
        label: name.to_owned(),
        subtitle: String::new(),
        open: Effect::Launch {
            app: app.to_owned(),
            with: BTreeMap::new(),
            then: Vec::new(),
        },
        scope: Value::Object(Map::new()),
    }
}

/// Name and app of every icon on the home screen, page by page, then the dock.
fn icons(apps: &BTreeMap<String, AppRuntime>) -> Vec<(String, String)> {
    let Some(home) = apps.get(HOME_APP) else {
        return Vec::new();
    };
    let list = |v: Value| v.as_array().cloned().unwrap_or_default();
    let mut all = list(get_path(&home.state, "pages"));
    all.push(get_path(&home.state, "dock"));
    all.into_iter()
        .flat_map(list)
        .map(|icon| {
            let app = display(&get_path(&icon, "app"));
            let app = if app.is_empty() {
                ELSEWHERE.to_owned()
            } else {
                app
            };
            (display(&get_path(&icon, "name")), app)
        })
        .collect()
}

/// How well an app's name fits what was typed: the name itself, its beginning, a later word.
fn rank(name: &str, query: &str) -> usize {
    let (name, query) = (name.to_lowercase(), query.trim().to_lowercase());
    if name == query {
        0
    } else if name.starts_with(&query) {
        1
    } else {
        2
    }
}

/// The items of `app` that `def` finds.
fn contents(app: &AppRuntime, def: &FindDef, query: &str) -> Vec<Found> {
    let typed = json!({ "query": query });
    let env = Env::new().with(&typed).with(&app.state);
    let items = match eval(&def.for_each, &env) {
        Ok(Value::Array(items)) => items,
        _ => Vec::new(),
    };
    let mut out = Vec::new();
    for (i, item) in items.into_iter().enumerate() {
        let scope = json!({ def.item.as_str(): item, "index": i, "query": query });
        let env = Env::new().with(&scope).with(&app.state);
        if eval_bool(&def.when, &env).unwrap_or(false) {
            out.push(Found {
                label: render_string(&def.label, &env),
                subtitle: render_string(&def.subtitle, &env),
                open: Effect::Launch {
                    app: app.def.twin.as_ref().map_or(&app.def.id, |t| &t.id).clone(),
                    with: BTreeMap::new(),
                    then: def.then.clone(),
                },
                scope,
            });
        }
    }
    out
}

/// What the search shows for what is typed in it now.
pub fn search(apps: &BTreeMap<String, AppRuntime>) -> Vec<Section> {
    let state = |path: &str| {
        apps.get(SPOTLIGHT)
            .map_or(Value::Null, |s| get_path(&s.state, path))
    };
    let query = display(&state("query"));
    let icons = icons(apps);
    if query.trim().is_empty() {
        let rows = icons.iter().take(SUGGESTED);
        return vec![Section {
            title: "Siri Suggestions".to_owned(),
            look: Look::Icons,
            rows: rows.map(|(name, app)| app_row(name, app)).collect(),
            more: false,
        }];
    }
    let mut out = Vec::new();
    let mut named: Vec<&(String, String)> = icons
        .iter()
        .filter(|(name, _)| finds(&Value::String(name.clone()), &query))
        .collect();
    named.sort_by_key(|(name, _)| rank(name, &query));
    let mut named = named.into_iter().map(|(name, app)| app_row(name, app));
    if let Some(best) = named.next() {
        out.push(Section {
            title: "Top Hit".to_owned(),
            look: Look::TopHit,
            rows: vec![best],
            more: false,
        });
    }
    let mut sections: Vec<(String, Vec<Found>)> = vec![("Apps".to_owned(), named.collect())];
    let mut seen: Vec<&str> = Vec::new();
    for (_, id) in &icons {
        let Some(app) = apps.get(id).filter(|_| !seen.contains(&id.as_str())) else {
            continue;
        };
        seen.push(id);
        for def in &app.def.finds {
            let title = def.section.clone().unwrap_or_else(|| app.def.name.clone());
            sections.push((title, contents(app, def, &query)));
        }
    }
    let whole = display(&state("whole"));
    for (title, mut rows) in sections.into_iter().filter(|(_, rows)| !rows.is_empty()) {
        let more = rows.len() > ROWS && title != whole;
        if more {
            rows.truncate(ROWS);
        }
        out.push(Section {
            title,
            look: Look::Rows,
            rows,
            more,
        });
    }
    out
}
