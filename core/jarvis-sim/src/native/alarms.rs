//! `alarm_set`, `timer_set`, `alarms_list` and `alarm_cancel`.
//!
//! What Jarvis sets rings like an alarm of the Clock app, but iOS shows it neither there nor to
//! Jarvis what is there. So these are a list of their own, `by_jarvis` in the Clock app's state,
//! which none of its screens shows: `{kind: "alarm" or "timer", title, at, repeats, seconds}`.

use serde_json::{json, Value};

use super::words::{fitting, key, names, quoted, sentence};
use super::{invalid, list_mut, list_of, text_of, Answer, Args};
use crate::dates::{When, DAY, WEEKDAYS};

/// Longest title of an alarm.
const MAX_TITLE: usize = 60;
/// How an alarm can repeat, and how often one that is cancelled rings.
const REPEATS: [&str; 4] = ["daily", "weekdays", "weekends", "weekly"];
const OFTEN: [&str; 5] = ["once", "daily", "weekdays", "weekends", "weekly"];

/// The days a repeating alarm rings on (0 is Sunday) and how an answer says it.
fn days(repeats: &str, first: &When) -> (Vec<usize>, String) {
    match repeats {
        "daily" => ((0..7).collect(), "every day".to_owned()),
        "weekdays" => ((1..6).collect(), "Monday to Friday".to_owned()),
        "weekends" => (vec![0, 6], "Saturday and Sunday".to_owned()),
        _ => {
            let day = first.weekday();
            let name = WEEKDAYS.get(day).copied().unwrap_or_default();
            (vec![day], format!("every {name}"))
        }
    }
}

struct Alarm {
    /// Its position in the list.
    at: usize,
    title: String,
    timer: bool,
    /// When it rings, or first rang.
    first: When,
    /// `daily`, `weekdays`, `weekends`, `weekly`; empty: once.
    repeats: String,
}

impl Alarm {
    /// When it rings next.
    fn next(&self, now: &When) -> When {
        if self.repeats.is_empty() {
            return self.first;
        }
        let (on, _) = days(&self.repeats, &self.first);
        let of_day = self.first.minutes() - self.first.day().minutes();
        (0..=7)
            .map(|n| When::of_minutes((now.number() + n) * DAY + of_day))
            .find(|w| w > now && on.contains(&w.weekday()))
            .unwrap_or(self.first)
    }

    /// `Wed 2026-03-11T07:00 “Gym”`; a repeating one with its days.
    fn entry(&self, now: &When) -> String {
        let (next, title) = (self.next(now), quoted(&self.title));
        if self.repeats.is_empty() {
            let kind = if self.timer { "timer " } else { "" };
            return format!("{kind}{} {title}", next.stamp());
        }
        let on = days(&self.repeats, &self.first).1;
        format!("{} {title}, {on} at {}", next.stamp(), clock(&next))
    }

    /// Nobody could tell the two apart.
    fn is_same(&self, other: &Alarm, now: &When) -> bool {
        self.timer == other.timer
            && self.repeats == other.repeats
            && key(&self.title) == key(&other.title)
            && self.next(now) == other.next(now)
    }

    fn json(&self, seconds: Option<i64>) -> Value {
        let kind = if self.timer { "timer" } else { "alarm" };
        let mut v = json!({
            "kind": kind, "title": self.title, "at": self.first.iso(), "repeats": self.repeats,
        });
        if let (Some(m), Some(s)) = (v.as_object_mut(), seconds) {
            m.insert("seconds".to_owned(), Value::from(s));
        }
        v
    }
}

/// `07:00`.
fn clock(when: &When) -> String {
    let iso = when.iso();
    iso.split_once('T')
        .map_or_else(String::new, |(_, clock)| clock.to_owned())
}

/// Those that still ring, the next one first.
fn current(state: &Value, now: &When) -> Vec<Alarm> {
    let all = list_of(state, "by_jarvis").iter().enumerate();
    let mut alarms: Vec<Alarm> = all
        .filter_map(|(at, item)| {
            Some(Alarm {
                at,
                title: text_of(item, "title"),
                timer: text_of(item, "kind") == "timer",
                first: When::parse(&text_of(item, "at"))?,
                repeats: text_of(item, "repeats"),
            })
        })
        .collect();
    alarms.sort_by(|a, b| (a.next(now), &a.title).cmp(&(b.next(now), &b.title)));
    alarms
}

/// Adds it to the list, unless the same one is there: two that ring together are never meant.
fn save(state: &mut Value, new: &Alarm, seconds: Option<i64>, now: &When) -> Result<(), String> {
    if let Some(same) = current(state, now).iter().find(|a| a.is_same(new, now)) {
        let entry = same.entry(now);
        return Err(format!("Nothing was set: it is there already, {entry}."));
    }
    if let Some(all) = list_mut(state, "by_jarvis") {
        all.push(new.json(seconds));
    }
    Ok(())
}

pub(super) fn set(args: Args<'_>, state: &mut Value, now: When) -> Answer {
    let first = args
        .moment("time")?
        .ok_or_else(|| invalid("time is missing"))?;
    let title = args.text_up_to("title", MAX_TITLE)?;
    let repeats = args.choice("repeats", &REPEATS)?.unwrap_or_default();
    if first <= now {
        let (at, now) = (first.stamp(), now.stamp());
        return Err(invalid(format!("{at} has passed: it is {now}")));
    }
    let new = Alarm {
        at: 0,
        title: title.unwrap_or_else(|| "Alarm".to_owned()),
        timer: false,
        first,
        repeats,
    };
    let mut remark = String::new();
    if !new.repeats.is_empty() {
        let (on, words) = days(&new.repeats, &first);
        if !on.contains(&first.weekday()) {
            let day = first.day().stamp();
            return Err(invalid(format!("{day} is not one of {words}: set that day as an alarm of its own, or give a first day that is")));
        }
        let next = new.next(&now);
        if next != first {
            remark = format!(" It rings from {} on, earlier than the time given: iOS cannot start a repeating alarm later.", next.stamp());
        }
    } else if first.minutes() - now.minutes() >= DAY {
        remark = " It keeps this moment: in another time zone it rings at another time of day."
            .to_owned();
    }
    save(state, &new, None, &now)?;
    Ok(format!("Alarm set: {}.{remark}", new.entry(&now)))
}

pub(super) fn start_timer(args: Args<'_>, state: &mut Value, now: When) -> Answer {
    let text = args
        .text("length")?
        .ok_or_else(|| invalid("length is missing"))?;
    let parts: Vec<i64> = text.split(':').filter_map(|p| p.parse().ok()).collect();
    let &[h, m, s] = parts.as_slice() else {
        let given = quoted(&text);
        return Err(invalid(format!(
            "{given} is no length: write HH:MM:SS, at most 23:59:59"
        )));
    };
    let seconds = h * 3_600 + m * 60 + s;
    if seconds == 0 {
        return Err(invalid("the length is zero"));
    }
    let new = Alarm {
        at: 0,
        title: args
            .text_up_to("title", MAX_TITLE)?
            .unwrap_or_else(|| "Timer".to_owned()),
        timer: true,
        first: When::of_minutes(now.minutes() + seconds / 60),
        repeats: String::new(),
    };
    save(state, &new, Some(seconds), &now)?;
    let words: Vec<String> = [(h, "hour"), (m, "minute"), (s, "second")]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, word)| format!("{n} {word}{}", if n == 1 { "" } else { "s" }))
        .collect();
    let (words, rings, title) = (words.join(" "), new.first.stamp(), quoted(&new.title));
    Ok(format!(
        "Timer started: {words}, it rings at {rings} {title}."
    ))
}

pub(super) fn list(state: &Value, now: When) -> String {
    let alarms = current(state, &now);
    if alarms.is_empty() {
        return "Jarvis has set no alarms or timers.".to_owned();
    }
    let entries: Vec<String> = alarms.iter().map(|a| a.entry(&now)).collect();
    sentence(
        "alarm or timer",
        "alarms and timers",
        " set by Jarvis",
        &entries,
    )
}

pub(super) fn cancel(args: Args<'_>, state: &mut Value, now: When) -> Answer {
    let title = args.text("title")?;
    let time = args.moment("time")?;
    let often = args.choice("repeats", &OFTEN)?;
    if title.is_none() && time.is_none() {
        return Err(invalid("give its title or its time"));
    }
    let all = current(state, &now);
    let entries = |of: &[&Alarm]| -> String {
        let entries: Vec<String> = of.iter().map(|a| a.entry(&now)).collect();
        fitting(&entries).0
    };
    let how_often = |a: &Alarm| {
        if a.repeats.is_empty() {
            "once".to_owned()
        } else {
            a.repeats.clone()
        }
    };
    let meant: Vec<&Alarm> = all
        .iter()
        .filter(|a| title.as_ref().is_none_or(|t| names(t, &a.title)))
        .filter(|a| time.is_none_or(|t| t == a.next(&now)))
        .filter(|a| often.as_ref().is_none_or(|o| *o == how_often(a)))
        .collect();
    let Some(first) = meant.first() else {
        let nothing = "Nothing was cancelled:";
        return Err(if all.is_empty() {
            format!("{nothing} Jarvis has set no alarms or timers. Those of the Clock app it cannot see.")
        } else {
            let set = entries(&all.iter().collect::<Vec<_>>());
            format!("{nothing} no such alarm or timer. Jarvis has set: {set}.")
        });
    };
    if meant.iter().any(|a| !a.is_same(first, &now)) {
        let (n, list) = (meant.len(), entries(&meant));
        return Err(format!("Nothing was cancelled: {n} match: {list}. Say which with title, time and repeats (once, or how often it rings)."));
    }
    if !first.repeats.is_empty() && often.is_none() {
        let (title, on) = (quoted(&first.title), days(&first.repeats, &first.first).1);
        let (at, repeats) = (clock(&first.next(&now)), &first.repeats);
        return Err(format!("Nothing was cancelled: {title} rings {on} at {at}, and one ring cannot be left out. Ask the owner whether to end all of them; if so, call again with repeats={repeats}."));
    }
    let entry = first.entry(&now);
    let days = if first.repeats.is_empty() {
        ""
    } else {
        " It rings on no day any more."
    };
    // Several that nobody can tell apart ring together: they go together.
    let n = meant.len();
    let times = if n > 1 {
        format!(" It was set {n} times; all are gone.")
    } else {
        String::new()
    };
    let gone: Vec<usize> = meant.iter().map(|a| a.at).collect();
    if let Some(all) = list_mut(state, "by_jarvis") {
        let mut at = 0;
        all.retain(|_| {
            at += 1;
            !gone.contains(&(at - 1))
        });
    }
    Ok(format!("Cancelled: {entry}.{days}{times}"))
}
