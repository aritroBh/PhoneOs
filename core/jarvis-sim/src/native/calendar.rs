//! `calendar_find`, `calendar_add` and `calendar_delete` on the Calendar app's `events`
//! (`{title, start, end, place, notes, repeats}`; a whole day has no time and no `end`).

use serde_json::{json, Value};

use super::words::{fitting, line, matches, names, one_of, quoted, sentence};
use super::{invalid, list_mut, list_of, text_of, Answer, Args};
use crate::dates::{When, DAY};
use crate::engine::insert;

/// Days one call may ask for.
const MAX_DAYS: i64 = 366;
/// The only calendar of this phone.
const CALENDAR: &str = "Home";

struct Event {
    /// Its position in the app's list.
    at: usize,
    title: String,
    /// The first minute of it, and the first after it.
    start: i64,
    end: i64,
    all_day: bool,
    place: String,
    notes: String,
    repeats: bool,
}

impl Event {
    fn read(at: usize, item: &Value) -> Option<Self> {
        let when = |key: &str| When::parse(&text_of(item, key));
        let start = when("start")?;
        let all_day = start.time.is_none();
        let end = match when("end") {
            Some(end) if all_day => end.minutes() + DAY,
            Some(end) => end.minutes(),
            None => start.minutes() + if all_day { DAY } else { 60 },
        };
        Some(Self {
            at,
            title: text_of(item, "title"),
            start: start.minutes(),
            end,
            all_day,
            place: text_of(item, "place"),
            notes: text_of(item, "notes"),
            repeats: item.get("repeats").and_then(Value::as_bool) == Some(true),
        })
    }

    /// `Fri 2026-03-13T19:30 to 22:00`.
    fn span(&self) -> String {
        let (start, end) = (When::of_minutes(self.start), When::of_minutes(self.end));
        if self.all_day {
            let last = When::of_minutes(self.end - 1).day();
            return if last <= start.day() {
                format!("{}, all day", start.day().stamp())
            } else {
                format!("{} to {}, all day", start.day().stamp(), last.stamp())
            };
        }
        if self.end <= self.start {
            return start.stamp();
        }
        if start.day() == end.day() {
            format!("{} to {}", start.stamp(), clock(&end))
        } else {
            format!("{} to {}", start.stamp(), end.stamp())
        }
    }

    /// `Fri 2026-03-13T19:30 to 22:00 “Dinner with Sam”, at Luigi's`.
    fn entry(&self, with_notes: bool) -> String {
        let mut text = format!("{} {}", self.span(), quoted(&self.title));
        let place = line(&self.place, 60);
        if !place.is_empty() {
            text.push_str(&format!(", at {place}"));
        }
        if self.repeats {
            text.push_str(", repeats");
        }
        let notes = line(&self.notes, 300);
        if with_notes && !notes.is_empty() {
            text.push_str(&format!(", notes: {notes}"));
        }
        text
    }
}

/// `19:30`.
fn clock(when: &When) -> String {
    let iso = when.iso();
    iso.split_once('T')
        .map_or_else(String::new, |(_, clock)| clock.to_owned())
}

/// The events that touch the minutes from `start` to before `end`, the first one first.
fn events(state: &Value, start: i64, end: i64) -> Vec<Event> {
    let all = list_of(state, "events").iter().enumerate();
    let mut found: Vec<Event> = all
        .filter_map(|(at, item)| Event::read(at, item))
        .filter(|e| e.start < end && e.end > start)
        .collect();
    found.sort_by(|a, b| (a.start, a.end, &a.title).cmp(&(b.start, b.end, &b.title)));
    found
}

pub(super) fn find(args: Args<'_>, state: &Value) -> Answer {
    let from = args
        .day("from")?
        .ok_or_else(|| invalid("from is missing"))?;
    let to = args.day("to")?.unwrap_or(from);
    if to < from {
        let (from, to) = (from.iso(), to.iso());
        return Err(invalid(format!("to ({to}) is before from ({from})")));
    }
    if to.number() - from.number() >= MAX_DAYS {
        return Err(invalid("that is more than a year: ask for fewer days"));
    }
    let text = args.text("text")?;
    let mut found = events(state, from.minutes(), to.minutes() + DAY);
    if let Some(text) = &text {
        found.retain(|e| matches(text, &[&e.title, &e.place]));
    }
    let days = if from == to {
        format!(" on {}", from.stamp())
    } else {
        format!(" from {} to {}", from.stamp(), to.stamp())
    };
    let with = text.map_or_else(String::new, |t| format!(" with {}", quoted(&t)));
    let about = format!("{with}{days}");
    if found.is_empty() {
        return Ok(format!("No events{about}."));
    }
    let entries: Vec<String> = found.iter().map(|e| e.entry(found.len() == 1)).collect();
    Ok(sentence("event", "events", &about, &entries))
}

pub(super) fn add(args: Args<'_>, state: &mut Value, now: When) -> Answer {
    let title = args.required("title")?;
    let (start, day, end) = (args.moment("start")?, args.day("day")?, args.moment("end")?);
    let place = args.text("place")?.unwrap_or_default();
    let notes = args.notes("notes")?.unwrap_or_default();
    if let Some(calendar) = args.text("calendar")? {
        one_of(&[CALENDAR.to_owned()], &calendar, "calendar")?;
    }
    let mut remarks = Vec::new();
    let (first, last) = match (start, day) {
        (None, None) => return Err(invalid("give start, or day for an all-day event")),
        (Some(_), Some(_)) => return Err(invalid("give either start or day, not both")),
        (None, Some(day)) => {
            if end.is_some() {
                return Err(invalid(
                    "an all-day event has no end: give start and end, or only day",
                ));
            }
            (day, None)
        }
        (Some(start), None) => {
            let until = end.unwrap_or_else(|| When::of_minutes(start.minutes() + 60));
            if until <= start {
                let (start, until) = (start.stamp(), until.stamp());
                return Err(invalid(format!(
                    "end ({until}) is not after start ({start})"
                )));
            }
            if end.is_none() {
                remarks.push("It ends an hour after it starts, because no end was given.");
            }
            (start, Some(until))
        }
    };
    let mut item =
        json!({ "title": title, "start": first.iso(), "place": place, "repeats": false });
    if let (Some(m), Some(last)) = (item.as_object_mut(), last) {
        m.insert("end".to_owned(), Value::String(last.iso()));
    }
    if let (Some(m), false) = (item.as_object_mut(), notes.is_empty()) {
        m.insert("notes".to_owned(), Value::String(notes));
    }
    let new = Event::read(0, &item).ok_or_else(|| "The event could not be saved.".to_owned())?;
    let same = |e: &Event| {
        e.start == new.start
            && e.all_day == new.all_day
            && super::words::key(&e.title) == super::words::key(&title)
    };
    if let Some(there) = events(state, new.start, new.end).iter().find(|e| same(e)) {
        let entry = there.entry(false);
        return Err(format!(
            "Nothing was added: this event is there already, {entry}."
        ));
    }
    if let Some(all) = list_mut(state, "events") {
        insert(all, item, Some("start"));
    }
    // As the app's own form notes it.
    let clock = first.clock();
    let (time, half) = clock.split_once(' ').unwrap_or_default();
    let (hour, minute) = time.split_once(':').unwrap_or_default();
    if let Some(added) = list_mut(state, "added") {
        added.push(json!({
            "title": title, "day": first.day_name(),
            "hour": hour, "minute": minute, "half": half, "place": place,
        }));
    }
    if new.end <= now.minutes() {
        remarks.push("This is in the past.");
    }
    let entry = new.entry(false);
    let mut said = vec![format!(
        "Added to the calendar {}: {entry}.",
        quoted(CALENDAR)
    )];
    said.extend(remarks.into_iter().map(str::to_owned));
    Ok(said.join(" "))
}

pub(super) fn delete(args: Args<'_>, state: &mut Value) -> Answer {
    let title = args.required("title")?;
    let day = args.day("day")?.ok_or_else(|| invalid("day is missing"))?;
    let start = args.moment("start")?;
    let mut there = events(state, day.minutes(), day.minutes() + DAY);
    there.retain(|e| e.start >= day.minutes());
    let named: Vec<&Event> = there.iter().filter(|e| names(&title, &e.title)).collect();
    let meant: Vec<&Event> = named
        .iter()
        .filter(|e| start.is_none_or(|s| s.minutes() == e.start))
        .copied()
        .collect();
    let entries = |of: &[&Event]| of.iter().map(|e| e.entry(false)).collect::<Vec<_>>();
    let on = day.stamp();
    let Some(event) = meant.first() else {
        let head = format!("Nothing was deleted: no event {} starts ", quoted(&title));
        let among = if named.is_empty() {
            there.iter().collect()
        } else {
            named
        };
        if among.is_empty() {
            return Err(format!("{head}on {on}, and there is no other that day."));
        }
        let (list, listed) = fitting(&entries(&among));
        let cut = if listed < among.len() {
            format!(" (the first {listed} of {})", among.len())
        } else {
            String::new()
        };
        return Err(format!("{head}then. On {on} there is{cut}: {list}."));
    };
    if meant.len() > 1 {
        let (n, list) = (meant.len(), fitting(&entries(&meant)).0);
        return Err(if start.is_none() {
            format!("Nothing was deleted: {n} events of this title are on {on}: {list}. Say which with start.")
        } else {
            format!("Nothing was deleted: {n} events of this title start at that time: {list}. Jarvis cannot tell them apart.")
        });
    }
    let (at, entry, name) = (event.at, event.entry(false), event.title.clone());
    let one = if event.repeats {
        " Only this one was deleted; the others of the series stay."
    } else {
        ""
    };
    if let Some(all) = list_mut(state, "events") {
        all.remove(at);
    }
    if let Some(removed) = list_mut(state, "removed") {
        removed.push(json!({ "title": name, "day": day.day_name() }));
    }
    let calendar = quoted(CALENDAR);
    Ok(format!(
        "Deleted from the calendar {calendar}: {entry}.{one}"
    ))
}
