//! Matching requests to skills: normalisation, slots, scores, ambiguity, cost.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use jarvis_testkit::CpuTimer;
use std::time::Duration;

use common::*;
use jarvis_skills::{Ambiguity, Skill, SkillMatch, MAX_TASK_CHARS};

fn best(matches: &[SkillMatch]) -> &SkillMatch {
    matches.first().expect("a match")
}

#[test]
fn literal_triggers_match_after_normalisation() {
    let s = store_with(vec![wifi_skill(), text_skill()]);
    for t in [
        "turn off wi-fi",
        "Turn off Wi-Fi.",
        "please   TURN OFF the WiFi",
        "Hey Jarvis, can you switch off the wi fi for me?",
        "disable wifi",
        "WiFi off!",
    ] {
        let m = s.match_task(t);
        assert_eq!(m.len(), 1, "{t:?}: {m:?}");
        assert_eq!(m[0].skill_id, "wifi-off");
        assert_eq!(m[0].score, 1000, "{t:?}");
        assert!(m[0].args.is_empty());
    }
    assert_eq!(
        s.match_task("turn off wi-fi")[0].matched_trigger,
        "turn off wi-fi"
    );
    assert_eq!(s.match_task("wifi off")[0].matched_trigger, "wifi off");
}

#[test]
fn high_overlap_matches_below_exact_and_low_overlap_does_not() {
    let s = store_with(vec![Skill {
        id: "morning".into(),
        name: "Morning briefing".into(),
        triggers: vec!["read my morning briefing aloud".into()],
        ..Skill::default()
    }]);
    // Same words, different order.
    let m = s.match_task("read aloud my morning briefing");
    assert_eq!(m.len(), 1);
    assert!(m[0].score < 1000 && m[0].score >= 600, "{}", m[0].score);
    // One extra word out of five still counts.
    assert_eq!(s.match_task("read my morning briefing aloud now").len(), 1);
    // Half the words do not.
    assert!(s.match_task("read my emails aloud").is_empty());
    assert!(s.match_task("briefing").is_empty());
}

#[test]
fn slots_capture_from_the_original_text() {
    let s = store_with(vec![text_skill()]);
    let m = s.match_task("text mom i am on my way");
    assert_eq!(m.len(), 1);
    let m = best(&m);
    assert_eq!(m.args["contact"], "mom");
    assert_eq!(
        m.args["message"], "i am on my way",
        "filler words inside a slot are kept"
    );
    assert_eq!(m.matched_trigger, "text {contact} {message}");
    assert!(m.missing.is_empty());

    let m = s.match_task("Please text Mom: I'm running late!");
    let m = best(&m);
    assert_eq!(m.args["contact"], "Mom");
    assert_eq!(m.args["message"], "I'm running late");

    let m = s.match_task("send Alex a message saying the train is late");
    let m = best(&m);
    assert_eq!(
        m.matched_trigger,
        "send {contact} a message saying {message}"
    );
    assert_eq!(m.args["contact"], "Alex");
    assert_eq!(m.args["message"], "the train is late");
    assert!(m.score > 800);

    // A slot needs at least one word.
    assert!(s.match_task("text mom").is_empty());
    assert!(s.match_task("text").is_empty());
    // Literals must come in order.
    assert!(s.match_task("mom text hi").is_empty());
}

/// WF-7: a value is what the owner wrote: with its sign, its currency and its symbols.
#[test]
fn a_slot_value_keeps_its_sign_and_its_symbols() {
    for (trigger, task, value) in [
        ("call {it}", "call +49 170 1234567", "+49 170 1234567"),
        (
            "set the thermostat to {it}",
            "Set the thermostat to -5",
            "-5",
        ),
        (
            "set the thermostat to {it} degrees",
            "set the thermostat to -.5 degrees",
            "-.5",
        ),
        ("pay bob {it}", "pay Bob $20.", "$20"),
        ("search for {it}", "search for C++", "C++"),
        ("tip {it} percent", "tip 12.5 percent", "12.5"),
    ] {
        let s = store_with(vec![Skill {
            id: "s".into(),
            name: "S".into(),
            triggers: vec![trigger.into()],
            params: vec![param("it", true)],
            ..Skill::default()
        }]);
        let m = s.match_task(task);
        assert_eq!(best(&m).args["it"], value, "{task}");
    }
}

#[test]
fn slot_followed_by_literal_takes_the_shortest_capture() {
    let s = store_with(vec![Skill {
        id: "remind".into(),
        name: "Reminder".into(),
        triggers: vec!["remind me to {task} at {time}".into()],
        params: vec![param("task", true), param("time", true)],
        ..Skill::default()
    }]);
    let m = s.match_task("Remind me to call the bank at 5pm");
    let m = best(&m);
    assert_eq!(m.args["task"], "call the bank");
    assert_eq!(m.args["time"], "5pm");
    // Trailing literals must be present.
    assert!(s.match_task("remind me to call the bank").is_empty());
}

#[test]
fn optional_params_and_missing_required_ones_are_reported() {
    let s = store_with(vec![Skill {
        id: "call".into(),
        name: "Call someone".into(),
        triggers: vec!["call {who}".into(), "make a call".into()],
        params: vec![param("who", true)],
        ..Skill::default()
    }]);
    let m = s.match_task("make a call");
    assert_eq!(m[0].missing, vec!["who".to_owned()]);
    let m = s.match_task("call grandma");
    assert!(m[0].missing.is_empty());
}

#[test]
fn disabled_skills_never_match() {
    let mut w = wifi_skill();
    w.enabled = false;
    let s = store_with(vec![w]);
    assert!(s.match_task("turn off wi-fi").is_empty());
}

#[test]
fn ambiguity_is_reported_not_guessed() {
    let mut other = wifi_skill();
    other.id = "wifi-off-quick".into();
    other.name = "Quick Wi-Fi off".into();
    let s = store_with(vec![wifi_skill(), other]);
    let m = s.match_task("turn off wifi");
    assert_eq!(m.len(), 2);
    assert!(m.is_ambiguous());
    assert!(m.as_slice().is_ambiguous());
    // Ties are ordered by id, deterministically.
    assert_eq!(m[0].skill_id, "wifi-off");
    assert_eq!(m[1].skill_id, "wifi-off-quick");

    // A clearly better match is not ambiguous: exact literal over a slotted one.
    let s = store_with(vec![
        Skill {
            id: "say-hi".into(),
            name: "Say hi to Mom".into(),
            triggers: vec!["text mom hello".into()],
            ..Skill::default()
        },
        text_skill(),
    ]);
    let m = s.match_task("text mom hello");
    assert_eq!(m.len(), 2);
    assert_eq!(m[0].skill_id, "say-hi");
    assert!(!m.is_ambiguous(), "{m:?}");
    assert!(!s.match_task("text mom see you").is_ambiguous());
}

#[test]
fn matching_is_deterministic() {
    let skills: Vec<Skill> = (0..40)
        .map(|i| Skill {
            id: format!("s{i:02}"),
            name: format!("Skill {i}"),
            triggers: vec![
                format!("open {{thing}} number {}", i % 5),
                "open the door".into(),
            ],
            params: vec![param("thing", true)],
            ..Skill::default()
        })
        .collect();
    let s = store_with(skills);
    let a = s.match_task("open the door");
    let b = s.match_task("open the door");
    assert_eq!(a, b);
    assert_eq!(a.len(), 40);
    let ids: Vec<&str> = a.iter().map(|m| m.skill_id.as_str()).collect();
    let mut sorted = ids.clone();
    sorted.sort_unstable();
    assert_eq!(ids, sorted);
}

#[test]
fn over_long_and_empty_requests_match_nothing() {
    let s = store_with(vec![wifi_skill(), text_skill()]);
    assert!(s.match_task("").is_empty());
    assert!(s.match_task("  please  ").is_empty());
    let long = format!("text mom {}", "a ".repeat(MAX_TASK_CHARS));
    assert!(s.match_task(&long).is_empty());
    // Just under the cap still matches.
    let ok = format!("text mom {}", "a".repeat(MAX_TASK_CHARS - 20));
    assert_eq!(s.match_task(&ok).len(), 1);
}

/// A skill with one slotted phrase, every slot required.
fn slotted(id: &str, trigger: &str, slots: &[&str]) -> Skill {
    Skill {
        id: id.into(),
        name: id.into(),
        triggers: vec![trigger.into()],
        params: slots.iter().map(|s| param(s, true)).collect(),
        ..Skill::default()
    }
}

/// The value of `slot` in the best match, which must be exact.
fn captured(s: &jarvis_skills::SkillStore, request: &str, slot: &str) -> String {
    let m = s.match_task(request);
    let m = m
        .first()
        .unwrap_or_else(|| panic!("{request:?} matches nothing"));
    assert!(m.exact, "{request:?}: {m:?}");
    m.args
        .get(slot)
        .unwrap_or_else(|| panic!("{request:?} has no {slot}: {m:?}"))
        .clone()
}

/// WF-7: "+49 170 1234567" arrived as "49 170 1234567" and "-5" as "5".
#[test]
fn a_value_keeps_the_signs_and_symbols_written_with_it() {
    let s = store_with(vec![
        slotted("call", "call {number}", &["number"]),
        slotted("heat", "set the thermostat to {temp}", &["temp"]),
        slotted("pay", "pay {who} {amount}", &["who", "amount"]),
        slotted("give", "give {amount} to {who}", &["amount", "who"]),
        slotted("search", "search for {query}", &["query"]),
        text_skill(),
    ]);
    for (request, slot, value) in [
        ("call +49 170 1234567", "number", "+49 170 1234567"),
        ("call: +49 170 1234567.", "number", "+49 170 1234567"),
        ("set the thermostat to -5", "temp", "-5"),
        ("set the thermostat to \u{2212}5", "temp", "\u{2212}5"),
        ("set the thermostat to - 5", "temp", "- 5"),
        ("set the thermostat to:-5", "temp", "-5"),
        ("set the thermostat to .5", "temp", ".5"),
        ("set the thermostat to 20\u{b0}", "temp", "20\u{b0}"),
        ("pay bob $20", "amount", "$20"),
        ("pay bob $20", "who", "bob"),
        ("pay bob 20 \u{20ac}.", "amount", "20 \u{20ac}"),
        ("give $20 to bob", "amount", "$20"),
        ("give 20 \u{20ac} to bob", "amount", "20 \u{20ac}"),
        ("give -5% to bob", "amount", "-5%"),
        ("search for C++", "query", "C++"),
        ("search for C++!", "query", "C++"),
        ("search for #jarvis", "query", "#jarvis"),
        ("text mom are you home?", "message", "are you home?"),
        ("text mom see you (soon)", "message", "see you (soon)"),
        (
            "text mom good night \u{2764}",
            "message",
            "good night \u{2764}",
        ),
        (
            "text mom \u{2764} good night",
            "message",
            "\u{2764} good night",
        ),
        ("text mom \u{2764} good night", "contact", "mom"),
        ("text mom on my way :)", "message", "on my way :)"),
        ("text mom she said \"hi\"", "message", "she said \"hi\""),
    ] {
        assert_eq!(captured(&s, request, slot), value, "{request:?}");
    }
}

/// What only separates a value from the words around it, or closes the sentence, is not part
/// of the value (as before WF-7).
#[test]
fn separators_and_closing_marks_stay_out_of_a_value() {
    let s = store_with(vec![
        slotted("search", "search for {query}", &["query"]),
        slotted("remind", "remind me to {task} at {time}", &["task", "time"]),
        text_skill(),
    ]);
    for (request, slot, value) in [
        ("Please text Mom: I'm running late!", "contact", "Mom"),
        (
            "Please text Mom: I'm running late!",
            "message",
            "I'm running late",
        ),
        ("text mom, running late...", "contact", "mom"),
        ("text mom, running late...", "message", "running late"),
        ("text mom - running late", "contact", "mom"),
        ("text mom - running late", "message", "running late"),
        ("text \"mom\" running late", "contact", "mom"),
        ("search for \"cats and dogs\"", "query", "cats and dogs"),
        ("\"search for cats\"", "query", "cats"),
        (
            "remind me to call the bank, please, at 5pm.",
            "task",
            "call the bank",
        ),
        ("remind me to call the bank, please, at 5pm.", "time", "5pm"),
    ] {
        assert_eq!(captured(&s, request, slot), value, "{request:?}");
    }
}

/// WF-12: "turn off" is one word (`disable`) by the time a request is compared, so a phrase
/// with a slot in the place of "off" never matched.
#[test]
fn a_slot_may_stand_for_one_word_of_an_equivalent_phrase() {
    let s = store_with(vec![
        slotted("lights", "turn {state} the lights", &["state"]),
        slotted("wifi", "switch {state} wifi", &["state"]),
        slotted("access", "log {way} of the portal", &["way"]),
        slotted("verb", "{verb} off the heating", &["verb"]),
        slotted(
            "room",
            "in the {room} turn {state} the fan",
            &["room", "state"],
        ),
    ]);
    for (request, id, slot, value) in [
        ("turn off the lights", "lights", "state", "off"),
        ("Please turn ON the lights!", "lights", "state", "ON"),
        ("switch off the lights", "lights", "state", "off"),
        ("switch on wifi", "wifi", "state", "on"),
        ("turn off Wi-Fi", "wifi", "state", "off"),
        ("log out of the portal", "access", "way", "out"),
        ("switch off the heating", "verb", "verb", "switch"),
        ("in the living room turn on the fan", "room", "state", "on"),
        (
            "in the living room turn on the fan",
            "room",
            "room",
            "living room",
        ),
        // Not one of the equivalent phrases: matched before, matched still.
        ("turn down the lights", "lights", "state", "down"),
    ] {
        let m = s.match_task(request);
        assert_eq!(best(&m).skill_id, id, "{request:?}: {m:?}");
        assert_eq!(captured(&s, request, slot), value, "{request:?}");
    }
    // The word is taken from the request, never made up; nothing else may stand beside it.
    for request in [
        "disable the lights",
        "turn off the kitchen lights",
        "turn the lights",
        "turn off",
    ] {
        assert!(s.match_task(request).is_empty(), "{request:?}");
    }
}

/// The same words with nothing else fixed in the phrase stay what they were: "log {what}" is
/// about logging something, not about "log in to my bank".
#[test]
fn an_equivalent_phrase_is_not_taken_apart_for_a_phrase_of_one_word() {
    let s = store_with(vec![
        slotted("log", "log {what}", &["what"]),
        slotted("turn", "turn {what}", &["what"]),
    ]);
    for request in ["log in to my bank", "log in", "turn off wifi", "turn off"] {
        assert!(s.match_task(request).is_empty(), "{request:?}");
    }
    assert_eq!(captured(&s, "log 80 kg", "what"), "80 kg");
}

/// A store at the limits: 500 skills, 12 slotted triggers each of ~120 characters.
fn worst_case_store() -> jarvis_skills::SkillStore {
    let skills: Vec<Skill> = (0..500)
        .map(|i| Skill {
            id: format!("skill-{i:03}"),
            name: format!("Skill {i}"),
            triggers: (0..12)
                .map(|t| {
                    format!(
                        "b {{p0}} b {{p1}} b {{p2}} b {{p3}} b {{p4}} b {{p5}} b {{p6}} b {{p7}} b end{t}"
                    )
                })
                .collect(),
            params: (0..8).map(|p| param(&format!("p{p}"), false)).collect(),
            ..Skill::default()
        })
        .collect();
    store_with(skills)
}

#[test]
fn huge_and_adversarial_inputs_finish_fast() {
    let s = worst_case_store();
    // A megabyte of text: refused by the length cap without scanning it all.
    let mb = "a ".repeat(500_000);
    let t = CpuTimer::now();
    assert!(s.match_task(&mb).is_empty());
    // A megabyte without spaces, and a megabyte of multi-byte characters.
    assert!(s.match_task(&"x".repeat(1_000_000)).is_empty());
    assert!(s.match_task(&"é".repeat(1_000_000)).is_empty());
    assert!(
        t.elapsed() < Duration::from_millis(500),
        "{:?}",
        t.elapsed()
    );

    // An input at the cap that passes the literal pre-check of every one of the 6,000
    // triggers and fails each only at the very end, so every slot table is filled:
    // "b b b ... b end0 b".
    let mut adversarial = "b ".repeat(240);
    adversarial.push_str("end0 b");
    assert!(adversarial.chars().count() <= MAX_TASK_CHARS);
    let t = CpuTimer::now();
    for _ in 0..3 {
        assert!(s.match_task(&adversarial).is_empty());
    }
    // And one that matches all 500 skills (trigger 0 each), capturing every slot.
    let matching = format!("{}end0", "b ".repeat(240));
    let m = s.match_task(&matching);
    assert_eq!(m.len(), 500);
    assert!(m.is_ambiguous());
    assert_eq!(m[0].args["p0"], "b");
    assert_eq!(m[0].args["p7"].split(' ').count(), 240 - 16);
    // Generous for debug builds; the point is no quadratic or exponential blow-up.
    assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
}
