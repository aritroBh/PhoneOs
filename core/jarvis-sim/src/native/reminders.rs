//! `reminders_find`, `reminders_add` and `reminders_done` on the Reminders app's `lists`
//! (`{name, items: [{title, due, notes}]}`).

use serde_json::{json, Value};

use super::words::{fitting, key, line, matches, names, one_of, quoted, sentence};
use super::{invalid, list_mut, list_of, text_of, Answer, Args};
use crate::dates::When;

/// Where a reminder goes when no list is named.
const DEFAULT_LIST: &str = "Home";

struct Reminder {
    /// The positions of its list and of itself in it.
    list: usize,
    at: usize,
    title: String,
    due: Option<When>,
    list_name: String,
}

impl Reminder {
    /// `“Buy milk”, due Fri 2026-03-13T09:00, list Groceries`.
    fn entry(&self) -> String {
        self.entry_up_to(60)
    }

    fn entry_up_to(&self, chars: usize) -> String {
        let due = self
            .due
            .map_or_else(String::new, |d| format!(", due {}", d.stamp()));
        let (title, list) = (line(&self.title, chars), line(&self.list_name, 40));
        format!("\u{201c}{title}\u{201d}{due}, list {list}")
    }
}

fn list_names(state: &Value) -> Vec<String> {
    let lists = list_of(state, "lists").iter();
    lists.map(|l| text_of(l, "name")).collect()
}

/// Every reminder that is not done: the one due first at the front, those without a date last.
fn open(state: &Value) -> Vec<Reminder> {
    let mut all = Vec::new();
    for (list, l) in list_of(state, "lists").iter().enumerate() {
        for (at, item) in list_of(l, "items").iter().enumerate() {
            all.push(Reminder {
                list,
                at,
                title: text_of(item, "title"),
                due: When::parse(&text_of(item, "due")),
                list_name: text_of(l, "name"),
            });
        }
    }
    let when = |r: &Reminder| r.due.map_or(i64::MAX, |d| d.minutes());
    all.sort_by(|a, b| (when(a), &a.title).cmp(&(when(b), &b.title)));
    all
}

/// The list the call names, if it names one.
fn list_given(args: Args<'_>, state: &Value) -> Result<Option<String>, String> {
    args.text("list")?
        .map(|given| one_of(&list_names(state), &given, "list"))
        .transpose()
}

pub(super) fn find(args: Args<'_>, state: &Value) -> Answer {
    let text = args.text("text")?;
    let list = list_given(args, state)?;
    let mut found = open(state);
    found.retain(|r| {
        text.as_ref().is_none_or(|t| matches(t, &[&r.title]))
            && list.as_ref().is_none_or(|l| r.list_name == *l)
    });
    let with = text.map_or_else(String::new, |t| format!(" with {}", quoted(&t)));
    let within = list.map_or_else(String::new, |l| format!(" in {}", quoted(&l)));
    let about = format!("{with}{within}");
    if found.is_empty() {
        return Ok(format!("No open reminders{about}."));
    }
    let entries: Vec<String> = found.iter().map(Reminder::entry).collect();
    Ok(sentence(
        "open reminder",
        "open reminders",
        &about,
        &entries,
    ))
}

pub(super) fn add(args: Args<'_>, state: &mut Value, now: When) -> Answer {
    let title = args.required("title")?;
    let (moment, day) = (args.moment("due")?, args.day("day")?);
    let notes = args.notes("notes")?.unwrap_or_default();
    let has_passed = |what: String, now: String| invalid(format!("{what} has passed: {now}"));
    let due = match (moment, day) {
        (Some(_), Some(_)) => return Err(invalid("give either due or day, not both")),
        (Some(at), None) if at <= now => {
            return Err(has_passed(at.stamp(), format!("it is {}", now.stamp())))
        }
        (None, Some(day)) if day < now.day() => {
            let today = now.day().stamp();
            return Err(has_passed(day.stamp(), format!("today is {today}")));
        }
        (moment, day) => moment.or(day),
    };
    let list = list_given(args, state)?;
    let same = |r: &Reminder| {
        key(&r.title) == key(&title)
            && r.due == due
            && list.as_ref().is_none_or(|l| r.list_name == *l)
    };
    if let Some(there) = open(state).iter().find(|r| same(r)) {
        let entry = there.entry();
        return Err(format!(
            "Nothing was added: this reminder is there already, {entry}."
        ));
    }
    let list_name = list.unwrap_or_else(|| DEFAULT_LIST.to_owned());
    let mut item = json!({ "title": title });
    if let Some(m) = item.as_object_mut() {
        if let Some(due) = due {
            m.insert("due".to_owned(), Value::String(due.iso()));
        }
        if !notes.is_empty() {
            m.insert("notes".to_owned(), Value::String(notes));
        }
    }
    let lists = list_mut(state, "lists").into_iter().flatten();
    if let Some(items) = lists
        .into_iter()
        .find(|l| text_of(l, "name") == list_name)
        .and_then(|l| list_mut(l, "items"))
    {
        items.push(item);
    }
    let due_iso = due.map(|d| d.iso()).unwrap_or_default();
    if let Some(added) = list_mut(state, "added") {
        added.push(json!({ "list": list_name, "title": title, "due": due_iso }));
    }
    let new = Reminder {
        list: 0,
        at: 0,
        title,
        due,
        list_name,
    };
    let quiet = if due.is_none() {
        " It has no date, so it will not alert."
    } else {
        ""
    };
    Ok(format!("Added: {}.{quiet}", new.entry()))
}

pub(super) fn done(args: Args<'_>, state: &mut Value) -> Answer {
    let title = args.required("title")?;
    let list = list_given(args, state)?;
    let day = args.day("day")?;
    let all = open(state);
    let there: Vec<&Reminder> = all
        .iter()
        .filter(|r| list.as_ref().is_none_or(|l| r.list_name == *l))
        .filter(|r| day.is_none_or(|d| r.due.map(When::day) == Some(d)))
        .collect();
    // One that is called exactly so is meant, before those that only begin like it.
    let exact = there.iter().filter(|r| key(&r.title) == key(&title));
    let mut named: Vec<&Reminder> = exact.copied().collect();
    if named.is_empty() {
        let like = there.iter().filter(|r| names(&title, &r.title));
        named = like.copied().collect();
    }
    let entries = |of: &[&Reminder], chars: usize| -> Vec<String> {
        of.iter().map(|r| r.entry_up_to(chars)).collect()
    };
    let Some(first) = named.first() else {
        let on = day.map_or_else(String::new, |d| format!(" due on {}", d.stamp()));
        let within = list.map_or_else(String::new, |l| format!(" in {}", quoted(&l)));
        let head = format!(
            "Nothing was changed: no open reminder{on} is called {}{within}.",
            quoted(&title)
        );
        if all.is_empty() {
            return Err(format!("{head} There are no open reminders."));
        }
        let every: Vec<&Reminder> = all.iter().collect();
        let (text, listed) = fitting(&entries(&every, 60));
        let cut = if listed < all.len() {
            format!(" (the first {listed} of {})", all.len())
        } else {
            String::new()
        };
        return Err(format!("{head} Open are{cut}: {text}."));
    };
    let n = named.len();
    if named.iter().any(|r| key(&r.title) != key(&first.title)) {
        let text = fitting(&entries(&named, 160)).0;
        return Err(format!("Nothing was changed: {n} open reminders begin like this: {text}. Say which with day, or with the whole title."));
    }
    if named.iter().any(|r| r.list_name != first.list_name) {
        let text = fitting(&entries(&named, 60)).0;
        return Err(format!(
            "Nothing was changed: {n} open reminders have this title: {text}. Say which with list."
        ));
    }
    let more = if n > 1 {
        let rest = n - 1;
        format!(" {rest} more of this title stay open; this was the one due first.")
    } else {
        String::new()
    };
    let (of, at, name, entry) = (first.list, first.at, first.title.clone(), first.entry());
    let list = list_mut(state, "lists").and_then(|l| l.get_mut(of));
    if let Some(items) = list.and_then(|l| list_mut(l, "items")) {
        items.remove(at);
    }
    if let Some(done) = list_mut(state, "done") {
        done.push(Value::String(name));
    }
    Ok(format!("Marked as done: {entry}.{more}"))
}
