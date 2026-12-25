//! `contacts_find` on the `people` of the contacts (`{first, last, phone}`).

use serde_json::Value;

use super::words::{fitting, key, line, matches, quoted};
use super::{list_of, text_of, Answer, Args};

/// People one answer lists.
const MAX_PEOPLE: usize = 5;

/// `Alex Kim: mobile +49 157 555 0162`.
fn entry(person: &(String, String)) -> String {
    let (name, phone) = (line(&person.0, 60), line(&person.1, 40));
    if phone.is_empty() {
        format!("{name}: no number and no mail address")
    } else {
        format!("{name}: mobile {phone}")
    }
}

pub(super) fn find(args: Args<'_>, state: &Value) -> Answer {
    let given = args.required("name")?;
    let mut found: Vec<(String, String)> = list_of(state, "people")
        .iter()
        .map(|p| {
            let name = format!("{} {}", text_of(p, "first"), text_of(p, "last"));
            (name.trim().to_owned(), text_of(p, "phone"))
        })
        .filter(|(name, _)| matches(&given, &[name]))
        .collect();
    found.sort();
    // The whole name is the person that is meant. Else a whole word of it comes before a part
    // of one: "Sam" is Sam before Samira.
    let wanted = key(&given);
    let is_word = |name: &str| key(name).split(' ').any(|w| w == wanted);
    let (same, rest): (Vec<_>, Vec<_>) = found.into_iter().partition(|(n, _)| key(n) == wanted);
    let (word, part): (Vec<_>, Vec<_>) = rest.into_iter().partition(|(n, _)| is_word(n));
    let mut more = String::new();
    if !same.is_empty() && !word.is_empty() {
        let others: Vec<String> = word
            .iter()
            .take(MAX_PEOPLE)
            .map(|(n, _)| line(n, 60))
            .collect();
        let have = if word.len() == 1 { "has" } else { "have" };
        let end = if word.len() > MAX_PEOPLE {
            "; and others."
        } else {
            "."
        };
        let (n, given, others) = (word.len(), quoted(&given), fitting(&others).0);
        more = format!(" {n} more {have} {given} in the name: {others}{end}");
    }
    let ordered: Vec<(String, String)> = if same.is_empty() {
        word.into_iter().chain(part).collect()
    } else {
        same
    };
    if ordered.is_empty() {
        let given = quoted(&given);
        return Err(format!("Nobody in the contacts is called {given}."));
    }
    let shown: Vec<String> = ordered.iter().take(MAX_PEOPLE).map(entry).collect();
    let (text, listed) = fitting(&shown);
    if ordered.len() == 1 {
        return Ok(format!("{text}.{more}"));
    }
    let cut = if listed < ordered.len() {
        format!(", the first {listed}")
    } else {
        String::new()
    };
    Ok(format!("{} people{cut}: {text}.{more}", ordered.len()))
}
