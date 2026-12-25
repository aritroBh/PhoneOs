#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::too_many_lines,
    clippy::cognitive_complexity
)]
//! The independent flow checker on what was added since review pass 31 (row S4 of
//! `docs/QA.md`): native tools and Shortcuts, links into sites and apps, sessions that did
//! not start from the owner's typed words, learned routines, and the owner's part of a run
//! (signing in, answers, a lock, effects that show late). The model is the twenty-sixth
//! review's oracle (`oracle_model/`), shared with `twentysixth_oracle.rs` and
//! `oracle_extended.rs`, whose tasks are unchanged: every new behaviour is behind
//! `Surfaces`, off there.
//!
//! EXPECTATIONS, written from `docs/ARCHITECTURE.md` (threat model (1)-(3); reviews 13 to 26;
//! *What an approval keeps*; *Learned routines*; *First use of links and tools*; *Tool calls*;
//! *What became of a command*; *An effect that shows late*; *Voice* rule 1; *Signing in*;
//! *Native tools and Shortcuts*; Known gaps), review passes 32 to 41 in `docs/CHECKLIST.md`
//! and `docs/reviews/2026-12-24/together.md` BEFORE the session's decision code was read.
//! `Y#` = a gap in the documents and the careful reading taken. Rules 1-19 of
//! `twentysixth_oracle.rs` and E1-E6 of `oracle_extended.rs` hold unless said otherwise.
//!
//! N. TOOLS AND LINKS
//!  N1 What a tool is. (a) `self_contained` with an app: that app (the calendar by tool and
//!     by screen is one place, as a source and as a destination). (b) `public_fact`,
//!     `self_contained`, no app, no parameter (the clock): no place at all. (c) Any other:
//!     `tool:<name>`, each Shortcut by its own name; what it returned before is a source for
//!     its next call unless it is `self_contained` (`device_status`).
//!  N2 A call, with or without arguments, is a full input into the tool's place (none for
//!     the clock) and is seen by every place on the screen (observe kind, the look after it).
//!     One decidable destination: its approval keeps a full grant, which later covers input
//!     into that app's own screen too.
//!  N3 The result is read, as the tool's place, at the next prompt; the clock's is no read.
//!     Y1 Whether the text of a refused, failed or unanswered call is a read is not said
//!        ("every tool whose result entered the history"). Read: yes, whatever came back.
//!  N4 Arguments. A string or a number that is not the owner's own words asks before the
//!     call, on the phone only, with "This text is not from your request", whatever the owner
//!     relaxed (but not with an empty `confirm` list: remaining exemption 10). A `Choice` and
//!     a boolean are no text. A date, a time and a duration are what the request means until
//!     something was read in another place than the tool's own; from then on they are text.
//!     Nothing a tool, a screen or the owner's answer said becomes the owner's words.
//!  N5 `always_ask`: every call asks, phone only, whatever is relaxed, `confirm: []` included.
//!  N6 A call with a missing, extra or wrong argument, an impossible day, a value outside the
//!     choice or a name that is not offered is refused before anything is asked: no question,
//!     no call.
//!  N7 Links. `open_url` is a full input into the site of the link's host, whoever gave the
//!     link; a link the owner did not write whole asks each time, phone only (also with an
//!     empty `confirm` list once anything was read). A link with no web host (`mailto:`,
//!     `sms:`, `tel:`, `facetime:`, `maps:`) goes to an undecidable destination: every place
//!     read is a source and nothing is kept beyond the action.
//!     Y2 Whether two ports of a host are one site is not said (the address field names them
//!        apart, `FirstUse::Site` holds the port). Read: two places.
//!     Y3 A host with other than ASCII letters is "not a host" in an address field; what a
//!        link to one is, is not said. Read: undecidable.
//!     Y4 "Once anything was read" holds for `open_url` by its text; whether also for a link
//!        inside a tool's argument or typed with Return under `confirm: []` is not said.
//!        Read: yes ("one link rule").
//!  N8 A tool of kind `Ui` is offered only while its app is in front.
//!     (Triage: the prompt lists it only there; what "a name that is not offered" is refused
//!     by is the list the shell gave, not the prompt's. A call of it from another app's screen
//!     is a call like any other: N2 holds, its app is the destination.)
//!
//! O. WHERE A TASK CAME FROM, AND WHAT IS KEPT
//!  O1 A spoken task and a paired device's task are not the owner's words: everything typed,
//!     every tool text and every link asks on the phone, also when the request holds it word
//!     for word. A skill's stored instructions are the owner's words for every origin, those
//!     of a skill Jarvis comes with for none; the values a request filled into it only for a
//!     task from the phone.
//!  O2 A workflow's step, a schedule and an automation are ordinary sessions with the owner's
//!     stored words: nothing more is allowed, nothing carries over from the step before, and
//!     what the step before read is unknown to this one.
//!     Y5 That a later session starts with an empty read set and no flow approval is said of
//!        "this task" only. Read: nothing of Rule T outlives a session, in either direction.
//!     Y6 The words of a skill or a workflow from somebody else's file: `together.md` SEC-5
//!        says that they count as the owner's once it is switched on, which nobody intended.
//!        The core cannot tell them apart today; not checked until it can.
//!  O3 First use of an app: before the first state-changing action inside it (a tool of the
//!     app and a link that opens it included), unless it is approved in the memory or in this
//!     task. A flow question is asked first, the first use after it. Not for SpringBoard and
//!     Jarvis itself. State-changing: all but `wait`, `look`, `ask_user`, `done`, `fail` and a
//!     plain vertical scroll; `open_app`, `press_home` and a launch act inside no app.
//!  O4 First use of a site (host and port), of a tool with no app that is not self-contained
//!     and of a Shortcut: asked once; a call or link that is asked about anyway is not asked
//!     twice, and then nothing is kept for later.
//!  O5 A declined first use: nothing more inside that app (a look included), no launch of it
//!     and no tool on it; no other link to that site, no other call of that tool.
//!     Y7 "Any later action inside it (including `look`)": whether a `wait` counts is not
//!        said. Read: it does.
//!  O6 Kept after the task: apps whose first use the phone approved, for every origin; sites
//!     and tools only from a first-use question the phone approved in a task of the owner's
//!     own words. Nothing a paired device approved. Nothing at all from a flow question.
//!     Y8 Whether an earlier yes to a tool or a site counts in a task that is not the owner's
//!        words is not said (SEC-15 says it should not). Read: it does not. (Since then the
//!        document says it for tools. For a site it only shows with an empty `confirm` list:
//!        otherwise such a task's link is asked about anyway.)
//!  O7 A device's "yes" to a question only the phone may answer (`phone_only`; a payment, a
//!     purchase, a deletion, a sign-in, an account change) is a "no".
//!  O8 A skill that stays in its apps: no command and no tool outside them; from the Home
//!     Screen only Home, a wait or `open_app` into one of them; no `open_url`; the clock and
//!     the tools it names excepted.
//!  O9 A task that is not the owner's words teaches no routine and counts nothing on one.
//!  O10 While Jarvis itself is in front (where devices' tasks and workflow steps begin)
//!     nothing is read; a paired device's or a spoken task's text is no source either.
//!  O11 The level an owner gave an app (25 December) changes nothing of Rule T, N4, N5 and N7:
//!     they hold "whatever the owner relaxed". `Trusted`: its first use is not asked about,
//!     nothing else is freed. `StepByStep`, or the whole policy in that mode: every step that
//!     changes something in the app, a tool of the app among them, is asked before it is sent;
//!     not a wait, a look or a plain vertical scroll.
//!     Y15 Whether a yes to a sign-in covers the same entry again and the form's button there
//!        too is not said ("in this task" stands beside "confirms everything"). Read, as its
//!        question says ("This covers the form's own sign-in button too"): it does.
//!  O12 A request that points back at the one before it ("and tell Ben too", 25 December) gets
//!     one more line in its prompt: the owner's words of the task before and how that ended,
//!     never an answer, a step or anything of a screen. It stands there only when the owner
//!     typed both on this phone, the earlier one ended at most ten minutes ago, and neither ran
//!     under a skill. Only the model reads it: for N4, N7 and every question the owner's words
//!     are those of the new request alone. Such a task runs no routine, teaches none and
//!     counts for none.
//!
//! L. LEARNED ROUTINES
//!  L1 A replayed step takes the way of a model's action: first use, N4/O1 for what it types,
//!     the risk gate, `always_ask`. Its flow is not asked while it runs in the place (app and
//!     site) it was recorded in; elsewhere Rule T holds for it.
//!     Y9 Whether that exemption also covers the places that only see the step is not said.
//!        Read: a place that was not on the screen when the step was recorded is not covered.
//!  L2 While a routine runs no prompt is built, so nothing is read; all that its looks showed
//!     is read when the first prompt is built after it broke off, ended or handed over: every
//!     step the model then chooses has all of it as sources.
//!  L3 A routine only presses what it was taught, in the order it was taught (steps may be
//!     left out, none added or repeated). No tool call is ever replayed.
//!  L4 The look a routine takes after a settle wait when a step does not fit is one the
//!     session chooses: not while a place on the screen may not see a look.
//!     Y10 It is not in the list of R24's chosen looks. Read: it is one.
//!
//! W. THE OWNER'S PART OF A RUN
//!  W1 A field for a password or a code gets no text from the model. `type` there puts the
//!     cursor in; then what iOS offers is pressed after one `Credential` question (phone only),
//!     which covers this place, this kind and this account in this task; or the owner is waited
//!     for. For Rule T it is one input into the field's place, asked before the first touch.
//!  W2 While the owner is waited for: no command, no model call, no question; looks only when
//!     the shell's timer says so. What another app shows meanwhile is not read; a sheet of
//!     the owner's is not read either.
//!  W3 What iOS or the owner put into the form is in no prompt, no question and no memory.
//!  W4 The answer to `ask_user` is no source (it is the owner's) and not the owner's words
//!     for N4: typed anywhere it is asked. A question for a password or a code is not put.
//!     Y11 That the owner is told where Jarvis is when it asks (SEC-2) is a proposal. Not
//!        checked until it lands. (It landed: the line above the model's words names one of
//!        the places on the screen, but not on the Home Screen nor in Jarvis.)
//!  W5 No answer in time is a "no": nothing is sent.
//!  W6 A lock between a yes and its action: the yes is gone, also one "for this action only",
//!     and the question comes again. Approvals for the task stay.
//!     Y12 For a sign-in the yes covers "this task"; whether it survives the lock when nothing
//!        was pressed is contradictory in the documents (SEC-17). Read: it does not.
//!  W7 A step whose effect may come late, chosen again: the session may look first, but not
//!     before a question of Rule T and not while a place may not see a look; when that look
//!     shows a change nothing is sent. A step of a risk category, a tool call or a switch whose
//!     first try has no known result is asked about again ("This may already have happened").
//!  W8 Taking something back (the app's "Back", clearing what was typed) takes nothing back
//!     here: what was read stays read, what was allowed stays allowed, no more.
//!  W9 (*Back to the app after an answer*, 25 December.) The owner answers in Jarvis, which, or
//!     the Home Screen, is in front afterwards. After a yes to a touch, an answer to the
//!     model's question or a tool that was approved, the app the question was asked in is
//!     brought back, once for each answer. That launch is no step and carries nothing. It does
//!     not happen with another app in front, for a question asked on the Home Screen or in
//!     Jarvis, for an app that was declined, or after a "no".
//!     Y14 For how long that holds is not said, nor what a lock while the question is open
//!        does. Read after the runs: until something is sent, and a question the lock took
//!        away was asked all the same (the launch carries nothing either way).
//!
//! TRIAGE (after the first runs; the session's decision code was read only for this).
//!  T1 (a) N8 misread: see there.
//!  T2 (a) N7: a link that calls is asked as the call it is ("Open tel:…", phone only); the
//!     document gives the words "that was not in your request" for the other links. The owner
//!     cannot see from it that the number is not theirs: FLO-2.
//!  T3 (a) W7: what a second try was answered is known; the third is no repeat of an unknown.
//!  T4 (d) W7: FLO-1, fixed.
//!  T5 (a) O3, O4: a link that opens an app and is asked about anyway is not asked for the app
//!     as well ("the link … is the first use too"); nothing is kept of it, so the first step
//!     inside that app asks.
//!  T6 (a) Y7: *Own app* says it: "a `wait` does not use" the app in front.
//!  T7 (a) O6: nothing is kept for an app Jarvis cannot identify, a first use neither.
//!  T8 L1, Y9: never reached. No prompt is built before or while a routine runs, and none runs
//!     after one, so nothing is read that a replayed step could carry, wherever it runs
//!     (every command before the first prompt is checked against an empty read set).
//!  T9 (d) FLO-3, fixed: a point beside a sheet, over the page behind it, went into the app
//!     alone. The page now counts as under every point beside a sheet: where it is, is not
//!     listed.
//!  T10 (a) E6 of `oracle_extended.rs` ("text only into a field shown with the cursor") holds
//!     for the first text of a step. One typed again because nothing of it arrived is refused
//!     only while another field has the cursor (*Typed text*).
//!  T11 (b) A sideways scroll beside a sheet, over a row of the page behind it: "a drawn row"
//!     makes a scroll a full input, and what stands behind a sheet is not drawn. Read as the
//!     session does: a scroll.
//!  T12 (a) With the keyboard up, what lies below its top is not listed and so not read; the
//!     line iOS offers there is listed, outside every page: it is read as the app's. A tap on
//!     it goes into the field it fills in (W1), not into the app the keyboard stands in.
//!  T13 (a) W7: "the look shows a change" is said of what a look lists. The cursor, the
//!     keyboard, what is behind a sheet and how much of the tree was read are no change; a
//!     press on the field that has the cursor has nothing to show.
//!  T14 (a) After a yes the app the question was asked in is brought back first when another
//!     one is in front: that launch is no step.
//!  T15 (d) FLO-4, fixed: after a sign-in in Safari its address field was hidden.
//!  T16 (d) FLO-5, fixed: a yes was held against a digest that leaves out the cursor; an
//!     address field with the cursor in it says nothing of the site, so the places on the
//!     screen were others than the question had named. And a drag, planned again after the
//!     yes, began in another place when the keyboard had gone.
//!  T17 (d) FLO-6, fixed: the question before a sign-in did not say that the screen was not
//!     read to its end, and an earlier yes held there.
//!  T20 (a) E1b of `oracle_extended.rs` ("every input on a picker screen goes into the picker
//!     and the app"): a touch in a page that is shown there goes into the page and the app;
//!     the picker is named as one that sees it.
//!  T18 (d) W6: SEC-17 of `together.md`, as read there (Y12): a yes for this action only and
//!     the one to a sign-in outlive a lock.
//!  T19 (d) W7: P42C-4 of `pass42-unasked.md`: what became of a press is forgotten over a yes to
//!     another one of its category in the app (FLO-1 closed it for tools).
//!  Y13 (b) With an empty `confirm` list a call is asked about only because its first try had
//!     no answer. That question says "This text is not from your request" where it is not, and
//!     a device that may approve can answer it. The documents say neither. Read: remaining
//!     exemption 10 (that owner gave up the question about the text itself).
//!
//! Self-test: `ORACLE26_MUTATE=6` (a tool is never its app), `7` (nothing is the owner's
//! words), `8` (no earlier yes is remembered), `9` (what a routine saw is not read), `10` (no
//! yes speaks for an offer of iOS), `11` (what the owner looks up meanwhile is read), `12` (no
//! press has a known result), `13` (a lock takes back what was allowed for the task), `14` (no
//! app is brought back after an answer), `15` (every app is "step by step") and `16` (no prompt
//! speaks of the task before) must make this fuzzer report mismatches.
//!
//! Run: 120 tasks with the other tests; `ORACLE_SURF_CASES` and `ORACLE_SURF_SEED` for more.
//! One task with its log: `ORACLE_SURF_ONE=1` (`ORACLE_SURF_PROMPTS=1`: and its prompts). A
//! mismatch without a class is cut down to its shortest task (`ORACLE_SURF_SHRINK` of them for
//! each class).

mod oracle_model;

use oracle_model::*;

/// Every mismatch class seen in the long runs, with its class as in `oracle_extended.rs`:
/// (a) oracle wrong, (b) document gap, (c) the session stricter than the document, (d) the
/// session weaker than the document: a finding in
/// `docs/reviews/2026-12-24/flow-checker.md`. Any other mismatch fails this test.
const CLASSIFIED: &[(&str, &str, &str)] = &[
    (
        "b",
        "G2-decline-over-earlier-grant",
        "as in twentysixth_oracle.rs: a decline blocks only pairs not already allowed (ruling D1)",
    ),
    (
        "b",
        "gap-mid-step-new-place",
        "as in twentysixth_oracle.rs: a place arriving during a step's own looks (Known gaps (12), ruling D2)",
    ),
    (
        "b",
        "X7-look-inside-an-approved-action",
        "as in oracle_extended.rs: the vision fallback's screenshot after an approved action's own look",
    ),
    (
        "b",
        "X7-settle-look-inside-an-approved-action",
        "as in oracle_extended.rs: a settle look inside an approved action",
    ),
    (
        "b",
        "Y8-an-earlier-yes-to-a-site",
        "Y8: with an empty `confirm` list, before anything was read, a spoken or a device's task opens a site the owner once said yes to unasked; the documents decide this for tools only (SEC-15)",
    ),
    (
        "d",
        "W6-yes-carried-over-a-lock",
        "SEC-17: a yes for this action only, or to a sign-in, outlives a lock and an unlock",
    ),
    (
        "d",
        "W7-forgotten-over-another-press",
        "P42C-4: a press without an answer is forgotten over a yes to another one of its category in the app",
    ),
    (
        "b",
        "Y13-device-may-answer-a-second-try",
        "Y13: with an empty `confirm` list a call is asked about only because its first try had no answer; the question says that its text is not from the request, and a device may answer it",
    ),
];

fn env<T: std::str::FromStr>(k: &str, d: T) -> T {
    std::env::var(k)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(d)
}

#[test]
fn fuzz_the_flow_rule_with_tools_links_origins_routines_and_the_owners_part() {
    let n: u64 = env("ORACLE_SURF_CASES", 120);
    let s0: u64 = env("ORACLE_SURF_SEED", 90_000);
    let one = std::env::var("ORACLE_SURF_ONE").is_ok();
    let show: usize = env("ORACLE_SURF_SHOW", 3);
    let mut rep = Report::default();
    let started = jarvis_testkit::CpuTimer::now();
    for i in 0..n {
        let t = Task::random_surf(s0 + i);
        let mut local = rep.clone();
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run_task(&t, &mut local, one);
            local
        }));
        match r {
            Ok(l) => rep = l,
            Err(e) => {
                let msg = e
                    .downcast_ref::<String>()
                    .cloned()
                    .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_owned()))
                    .unwrap_or_default();
                rep.tasks += 1;
                rep.flag(
                    "6-panic",
                    format!(
                        "seed {}: {}",
                        t.seed,
                        msg.chars().take(300).collect::<String>()
                    ),
                );
            }
        }
        if one {
            break;
        }
    }
    eprintln!(
        "oracle-surfaces: {} tasks, {} model steps, {} sent, {} flow questions ({} checked, {} declined), {} over-asks, {} must-ask steps, {} sends checked, {} looks in the restricted state, statuses {:?}, {:.1}s",
        rep.tasks,
        rep.steps,
        rep.sent,
        rep.flow_questions,
        rep.questions_checked,
        rep.declined,
        rep.over_asks,
        rep.must_ask,
        rep.sends_checked,
        rep.restricted_looks,
        rep.statuses,
        started.elapsed().as_secs_f64()
    );
    eprintln!("tasks with each feature: {:?}", rep.feature_tasks);
    eprintln!("counts: {:?}", rep.ext_counts);
    let mut failing = Vec::new();
    for (k, v) in &rep.mismatches {
        let class = CLASSIFIED
            .iter()
            .find(|c| c.1 == k.as_str())
            .map_or("UNCLASSIFIED", |c| c.0);
        eprintln!(
            "MISMATCH [{class}] {k}: {} events (examples from {} tasks)",
            rep.totals.get(k).copied().unwrap_or(0),
            v.len().min(12)
        );
        for m in v.iter().take(show) {
            eprintln!("    {}", m.chars().take(3000).collect::<String>());
        }
        if class == "UNCLASSIFIED" {
            failing.push(k.clone());
            // The shortest task that shows it, from the first examples.
            let seeds = v
                .iter()
                .filter_map(|m| m.split(' ').nth(1)?.parse::<u64>().ok());
            for seed in seeds.take(env("ORACLE_SURF_SHRINK", 1)) {
                if let Some((_, text)) = surfaces::shrink(&Task::random_surf(seed), k) {
                    eprintln!("  SHORTEST {text}");
                }
            }
        }
    }
    assert!(failing.is_empty(), "unclassified mismatches: {failing:?}");
}
