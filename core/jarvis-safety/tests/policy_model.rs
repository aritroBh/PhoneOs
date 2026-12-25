//! The structural policy model: denied categories, StepByStep, per-app trust levels,
//! first-use targets, and the `Unverified` / `Call` categories that replace the old
//! stopgaps.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

mod common;

use common::{app_screen, button, el, label, screen};
use jarvis_proto::{
    Action, AppRule, CompactScreen, ConfirmRequest, Direction, Policy, PolicyMode, RiskCategory,
    Role, Tier, ToolSpec, TrustLevel,
};
use jarvis_safety::{
    app_level, changes_state, check_app, classify, evaluate, first_use_app, first_use_request,
    gate, gate_in, label_is_foreign, mode_level, Decision, Gate, TRUSTED_ALLOWED,
};

fn tap(i: u32) -> Action {
    Action::Tap { element: i }
}

fn decision_category(d: &Decision) -> Option<RiskCategory> {
    match d {
        Decision::Confirm(ConfirmRequest { category, .. }) => Some(*category),
        _ => None,
    }
}

fn shop(elements: Vec<jarvis_proto::Element>) -> CompactScreen {
    screen("com.example.shop", "Shop", elements)
}

fn settings_switch() -> CompactScreen {
    screen(
        "com.apple.Preferences",
        "Settings",
        vec![label(1, "Wi-Fi"), el(2, Role::Switch, "Wi-Fi")],
    )
}

fn tool(name: &str, app: Option<&str>, risk: RiskCategory) -> ToolSpec {
    ToolSpec {
        name: name.to_owned(),
        description: String::new(),
        params: vec![],
        tier: Tier::Native,
        risk,
        app: app.map(str::to_owned),
        self_contained: false,
        public_fact: false,
        always_ask: false,
        keywords: Vec::new(),
    }
}

#[test]
fn deny_categories_deny_and_none_is_never_denied() {
    let p = Policy {
        deny_categories: vec![RiskCategory::Payment, RiskCategory::None],
        ..Policy::default()
    };
    assert_eq!(gate(&p, RiskCategory::Payment), Gate::Deny);
    assert_eq!(gate(&p, RiskCategory::Delete), Gate::Confirm);
    assert_eq!(gate(&p, RiskCategory::None), Gate::Allow);
    let s = app_screen(vec![label(1, "Total $42.10"), button(2, "Pay $42.10")]);
    assert!(matches!(evaluate(&p, &tap(2), &s, None), Decision::Deny(_)));
    // A harmless tap on the same policy still runs.
    let s = app_screen(vec![button(1, "Next")]);
    assert_eq!(evaluate(&p, &tap(1), &s, None), Decision::Allow);
    // Denied categories win over Trusted and StepByStep.
    for level in [
        TrustLevel::Trusted,
        TrustLevel::StepByStep,
        TrustLevel::Guarded,
    ] {
        let s = app_screen(vec![button(1, "Pay")]);
        assert_eq!(
            gate_in(&p, RiskCategory::Payment, level, &tap(1), &s),
            Gate::Deny
        );
    }
}

#[test]
fn non_english_and_unlabeled_controls_are_unverified() {
    // The tables of other languages (`src/lang.rs`) read German, French and Spanish now, so
    // "Bezahlen", "Jetzt kaufen", "Löschen", "Payer" and "Enviar" moved from `Unverified` to
    // what they do (the next loop); a language without a table (Finnish "send", Slovak
    // "delete") stays `Unverified`, as every foreign label was before.
    for lbl in ["Lähetä", "Zmazať", "Café", "Ünïcödé"] {
        assert!(label_is_foreign(lbl), "{lbl}");
        let s = app_screen(vec![button(1, lbl)]);
        assert_eq!(
            classify(&tap(1), &s, None),
            RiskCategory::Unverified,
            "{lbl}"
        );
        assert_eq!(
            decision_category(&evaluate(&Policy::default(), &tap(1), &s, None)),
            Some(RiskCategory::Unverified),
            "{lbl}"
        );
    }
    for (lbl, category) in [
        ("Bezahlen", RiskCategory::Payment),
        ("Jetzt kaufen", RiskCategory::Purchase),
        ("Löschen", RiskCategory::Delete),
        ("Payer", RiskCategory::Payment),
        ("Enviar", RiskCategory::SendMessage),
    ] {
        assert!(label_is_foreign(lbl), "{lbl}");
        let s = app_screen(vec![button(1, lbl)]);
        assert_eq!(classify(&tap(1), &s, None), category, "{lbl}");
        assert_eq!(
            decision_category(&evaluate(&Policy::default(), &tap(1), &s, None)),
            Some(category),
            "{lbl}"
        );
    }
    for lbl in ["Send", "Next", "Settings", "42"] {
        assert!(!label_is_foreign(lbl), "{lbl}");
    }
    // A definite English signal on the same label still wins.
    let s = app_screen(vec![button(1, "Pay · Bezahlen")]);
    assert_eq!(classify(&tap(1), &s, None), RiskCategory::Payment);
    // Rows carry names with accents: a "Café Central" row is content, not a control.
    let s = app_screen(vec![el(1, Role::Cell, "Café Central")]);
    assert_eq!(classify(&tap(1), &s, None), RiskCategory::None);
    // ...but a foreign action word on a row is still read (a `Payment`; `Unverified` before
    // there was a table of German).
    let s = app_screen(vec![el(1, Role::Cell, "Bezahlen")]);
    assert_eq!(classify(&tap(1), &s, None), RiskCategory::Payment);
    // Unlabeled buttons and unknown symbol names.
    for lbl in ["", "chevron.right", "ellipsis.circle"] {
        let s = app_screen(vec![button(1, lbl)]);
        assert_eq!(
            classify(&tap(1), &s, None),
            RiskCategory::Unverified,
            "{lbl:?}"
        );
    }
    // Context still wins over "unknown": a trash prompt makes an unlabeled button Delete.
    let s = app_screen(vec![label(1, "Delete this photo?"), button(2, "")]);
    assert_eq!(classify(&tap(2), &s, None), RiskCategory::Delete);
    // Review pass 41 (b): a tab in a language the tables do not have is asked as a button
    // there is (Finnish "profile"; was `None`: its role alone let it pass, under a deny of any
    // category too). The German "Kasse" that stood here is read now, and asks like "Checkout".
    let s = app_screen(vec![el(1, Role::Tab, "Käyttäjä")]);
    assert!(label_is_foreign("Käyttäjä"));
    assert_eq!(classify(&tap(1), &s, None), RiskCategory::Unverified);
    let s = app_screen(vec![el(1, Role::Tab, "Search")]);
    assert_eq!(classify(&tap(1), &s, None), RiskCategory::None);
    for lbl in ["Kasse", "Checkout"] {
        let s = app_screen(vec![el(1, Role::Tab, lbl)]);
        assert_eq!(classify(&tap(1), &s, None), RiskCategory::Purchase, "{lbl}");
    }
    // Tool calls without a spec are unverified (and evaluate denies them).
    let call = Action::CallTool {
        name: "mystery".to_owned(),
        args: serde_json::json!({}),
    };
    assert_eq!(classify(&call, &s, None), RiskCategory::Unverified);
    assert!(matches!(
        evaluate(&Policy::default(), &call, &s, None),
        Decision::Deny(_)
    ));
}

#[test]
fn call_placing_rows_and_urls_are_call() {
    let s = screen(
        "com.apple.mobilephone",
        "Phone",
        vec![label(1, "Favorites"), el(2, Role::Cell, "Mom")],
    );
    assert_eq!(classify(&tap(2), &s, None), RiskCategory::Call);
    let req = match evaluate(&Policy::default(), &tap(2), &s, None) {
        Decision::Confirm(r) => r,
        other => panic!("{other:?}"),
    };
    assert_eq!(req.category, RiskCategory::Call);
    // Fourth review: the text stacked above the target names its group.
    assert_eq!(req.summary, "Tap \"Mom\" under \"Favorites\" in Phone");
    let s = screen(
        "com.apple.facetime",
        "FaceTime",
        vec![el(1, Role::Cell, "Alex")],
    );
    assert_eq!(classify(&tap(1), &s, None), RiskCategory::Call);
    for url in [
        "tel:+14155550123",
        "telprompt:5550123",
        "facetime-audio:alex@example.com",
    ] {
        let a = Action::OpenUrl {
            url: url.to_owned(),
        };
        assert_eq!(classify(&a, &s, None), RiskCategory::Call, "{url}");
    }
    // A Call-only confirm list still asks for calls but not for messages.
    let p = Policy {
        confirm: vec![RiskCategory::Call],
        ..Policy::default()
    };
    let s = screen(
        "com.apple.mobilephone",
        "Phone",
        vec![el(1, Role::Cell, "Mom")],
    );
    assert_eq!(
        decision_category(&evaluate(&p, &tap(1), &s, None)),
        Some(RiskCategory::Call)
    );
    let s = app_screen(vec![button(1, "Send")]);
    assert_eq!(evaluate(&p, &tap(1), &s, None), Decision::Allow);
}

#[test]
fn step_by_step_confirms_every_state_change() {
    let p = Policy {
        mode: PolicyMode::StepByStep,
        ..Policy::default()
    };
    let s = shop(vec![
        button(1, "Next"),
        el(2, Role::TextField, "Search"),
        el(3, Role::Picker, "Size"),
        el(4, Role::Table, "Results"),
        button(5, "Delete"),
    ]);
    let confirms = [
        tap(1),
        tap(2),
        Action::Type {
            element: Some(2),
            text: "shoes".to_owned(),
            submit: false,
        },
        Action::Clear { element: 2 },
        Action::Scroll {
            direction: Direction::Down,
            element: Some(3),
        },
        Action::Scroll {
            direction: Direction::Left,
            element: None,
        },
        Action::Swipe {
            direction: Direction::Up,
            element: None,
        },
        Action::PressHome,
        Action::OpenApp {
            app: "com.apple.Preferences".to_owned(),
        },
        Action::OpenUrl {
            url: "https://example.com".to_owned(),
        },
    ];
    for a in &confirms {
        assert!(changes_state(a, &s), "{a:?}");
        let d = evaluate(&p, a, &s, None);
        assert!(matches!(d, Decision::Confirm(_)), "{a:?}: {d:?}");
    }
    // Harmless-looking steps ask with category None and a readable summary.
    let plain = shop(vec![button(1, "Next")]);
    match evaluate(&p, &tap(1), &plain, None) {
        Decision::Confirm(r) => {
            assert_eq!(r.category, RiskCategory::None);
            assert_eq!(r.summary, "Tap \"Next\" in Shop");
            assert_eq!(r.app, "com.example.shop");
        }
        other => panic!("{other:?}"),
    }
    // Risky steps keep their category.
    assert_eq!(
        decision_category(&evaluate(&p, &tap(5), &s, None)),
        Some(RiskCategory::Delete)
    );
    let allowed = [
        Action::Wait { ms: 500 },
        Action::Look,
        Action::AskUser {
            question: "Which size?".to_owned(),
        },
        Action::Scroll {
            direction: Direction::Down,
            element: None,
        },
        Action::Scroll {
            direction: Direction::Up,
            element: Some(4),
        },
    ];
    for a in &allowed {
        assert!(!changes_state(a, &s), "{a:?}");
        assert_eq!(evaluate(&p, a, &s, None), Decision::Allow, "{a:?}");
    }
    assert!(!changes_state(
        &Action::Done {
            summary: String::new()
        },
        &s
    ));
    assert!(!changes_state(
        &Action::Fail {
            reason: String::new()
        },
        &s
    ));
    // Tool calls are steps too.
    let t = tool("create_note", None, RiskCategory::None);
    let call = Action::CallTool {
        name: "create_note".to_owned(),
        args: serde_json::json!({"text": "milk"}),
    };
    assert!(matches!(
        evaluate(&p, &call, &s, Some(&t)),
        Decision::Confirm(_)
    ));
}

#[test]
fn app_rules_set_the_level_with_longest_prefix() {
    let p = Policy {
        app_rules: vec![
            AppRule::new("com.example", TrustLevel::Denied),
            AppRule::new("com.example.shop", TrustLevel::StepByStep),
            AppRule::new("com.example.shop.lite", TrustLevel::Trusted),
            AppRule::new("com.apple.Preferences", TrustLevel::Trusted),
        ],
        ..Policy::default()
    };
    assert_eq!(app_level(&p, "com.example.mail"), TrustLevel::Denied);
    assert_eq!(app_level(&p, "COM.EXAMPLE.SHOP"), TrustLevel::StepByStep);
    assert_eq!(app_level(&p, "com.example.shop.lite"), TrustLevel::Trusted);
    assert_eq!(app_level(&p, "com.apple.Preferences"), TrustLevel::Trusted);
    // Prefixes match whole components only.
    assert_eq!(app_level(&p, "com.examples.app"), TrustLevel::Guarded);
    assert_eq!(app_level(&p, "com.other"), TrustLevel::Guarded);
    // The deny list wins over any rule.
    let mut q = p.clone();
    q.app_rules
        .push(AppRule::new("com.apple.Passwords", TrustLevel::Trusted));
    assert_eq!(app_level(&q, "com.apple.Passwords"), TrustLevel::Denied);
    // Unlisted apps follow the mode.
    let step = Policy {
        mode: PolicyMode::StepByStep,
        ..p.clone()
    };
    assert_eq!(app_level(&step, "com.other"), TrustLevel::StepByStep);
    assert_eq!(
        app_level(&step, "com.example.shop.lite"),
        TrustLevel::Trusted
    );

    // The StepByStep app asks for a plain tap; a Guarded app does not.
    let s = shop(vec![button(1, "Next")]);
    assert!(matches!(
        evaluate(&p, &tap(1), &s, None),
        Decision::Confirm(_)
    ));
    let s = screen("com.other", "Other", vec![button(1, "Next")]);
    assert_eq!(evaluate(&p, &tap(1), &s, None), Decision::Allow);
}

/// The owner typed `com.apple.maps` and later denied the app under its real id: both rules
/// fit it equally well, and the first one used to count. The stricter one does, in any order.
#[test]
fn two_rules_for_one_app_take_the_stricter() {
    use TrustLevel::{Denied, Guarded, StepByStep, Trusted};
    let from_strict = [Denied, StepByStep, Guarded, Trusted];
    for (i, strict) in from_strict.iter().enumerate() {
        for loose in &from_strict[i..] {
            for (first, second) in [(strict, loose), (loose, strict)] {
                let p = Policy {
                    app_rules: vec![
                        AppRule::new("com.apple.maps", *first),
                        AppRule::new("com.apple.Maps.*", *second),
                    ],
                    ..Policy::default()
                };
                for app in ["com.apple.Maps", "com.apple.maps", "COM.APPLE.MAPS"] {
                    assert_eq!(app_level(&p, app), *strict, "{first:?} then {second:?}");
                    assert_eq!(check_app(&p, app).is_denied(), *strict == Denied);
                }
            }
        }
    }

    // Denied counts everywhere the id is asked about: acting there, opening it, a link to it.
    let p = Policy {
        app_rules: vec![
            AppRule::new("com.apple.maps", Trusted),
            AppRule::new("com.apple.Maps", Denied),
        ],
        ..Policy::default()
    };
    let there = screen("com.apple.Maps", "Maps", vec![button(1, "Directions")]);
    let home = screen("com.apple.springboard", "Home", vec![]);
    let open = Action::OpenApp {
        app: "com.apple.Maps".to_owned(),
    };
    let link = Action::OpenUrl {
        url: "maps://?q=coffee".to_owned(),
    };
    for (action, on) in [(&tap(1), &there), (&open, &home), (&link, &home)] {
        assert!(
            matches!(evaluate(&p, action, on, None), Decision::Deny(_)),
            "{action:?}"
        );
    }
}

/// SEC-8: a level set for one app is no word about another whose id goes on after it: that can
/// be a stranger's app. Only what holds Jarvis back covers it as well.
#[test]
fn a_rule_for_one_app_frees_no_other() {
    use TrustLevel::{Denied, Guarded, StepByStep, Trusted};
    let level = |mode, rules: &[(&str, TrustLevel)], app: &str| {
        let policy = Policy {
            mode,
            app_rules: rules.iter().map(|(p, l)| AppRule::new(*p, *l)).collect(),
            ..Policy::default()
        };
        app_level(&policy, app)
    };
    let (shop, deals) = ("com.example.shop", "com.example.shop.deals");
    for (mode, unset) in [
        (PolicyMode::Guarded, Guarded),
        (PolicyMode::StepByStep, StepByStep),
    ] {
        for own in [Trusted, Guarded, StepByStep, Denied] {
            // The app itself has its level, in any capitals.
            assert_eq!(level(mode, &[("COM.example.Shop", own)], shop), own);
            // The other one: the stricter of that level and the one for all apps.
            let strict = own == Denied || (own == StepByStep && unset == Guarded);
            let other = if strict { own } else { unset };
            assert_eq!(
                level(mode, &[(shop, own)], deals),
                other,
                "{mode:?} {own:?}"
            );
            // Below a denied maker it stays denied, whatever the shop is set to.
            let maker = [("com.example", Denied), (shop, own)];
            assert_eq!(level(mode, &maker, shop), own);
            assert_eq!(level(mode, &maker, deals), Denied, "{mode:?} {own:?}");
            // Below a trusted maker the shop's own level still holds it back.
            let maker = [("com.example", Trusted), (shop, own)];
            assert_eq!(level(mode, &maker, deals), own);
            // One or two parts, or a `*` or `.` at the end, stand for all of them.
            for family in [
                "com",
                "com.example",
                "com.example.shop.*",
                "com.example.shop.",
            ] {
                assert_eq!(level(mode, &[(family, own)], deals), own, "{family}");
            }
        }
    }
    // The one such pair in the shell's catalog.
    let music = [("com.apple.Music", Trusted)];
    let mode = PolicyMode::Guarded;
    assert_eq!(level(mode, &music, "com.apple.Music"), Trusted);
    assert_eq!(level(mode, &music, "com.apple.music.classical"), Guarded);
    let music = [("com.apple.Music", Denied)];
    assert_eq!(level(mode, &music, "com.apple.music.classical"), Denied);
}

/// Numbers from a seed (xorshift), so a failure can be repeated.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % n as u64).unwrap()
    }

    fn pick<'a, T: ?Sized>(&mut self, from: &[&'a T]) -> &'a T {
        from[self.below(from.len())]
    }

    /// `id` in random capitals.
    fn spelled(&mut self, id: &str) -> String {
        id.chars()
            .map(|c| match self.below(3) {
                0 => c.to_ascii_uppercase(),
                _ => c,
            })
            .collect()
    }
}

/// Whether a rule for `rule` (small letters, no `*`) is about `app`: that very id, or one that
/// goes on after it at a dot.
fn is_about(rule: &str, app: &str) -> bool {
    app == rule || app.starts_with(&format!("{rule}."))
}

/// Whatever rules stand beside each other, in whatever order and capitals: an app whose longest
/// rules hold a `Denied` one is denied, and no app is freer than the strictest of its longest
/// rules, or without any the mode, makes it.
#[test]
fn a_denied_app_stays_denied_among_any_other_rules() {
    use TrustLevel::{Denied, Guarded, StepByStep, Trusted};
    const IDS: &[&str] = &[
        "com",
        "com.example",
        "com.examples",
        "com.example.shop",
        "com.example.shop.lite",
        "com.example.shop.lite.beta",
        "com.example.shopping",
    ];
    let strictness = |level| {
        [Trusted, Guarded, StepByStep, Denied]
            .iter()
            .position(|l| *l == level)
    };
    let (mut denied, mut stricter) = (0, 0);
    for seed in 1..=20_000_u64 {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let rules: Vec<(&str, TrustLevel)> = (0..=rng.below(6))
            .map(|_| {
                let level = *rng.pick(&[&Denied, &StepByStep, &Guarded, &Trusted]);
                (rng.pick(IDS), level)
            })
            .collect();
        let policy = Policy {
            mode: *rng.pick(&[&PolicyMode::Guarded, &PolicyMode::StepByStep]),
            app_rules: rules
                .iter()
                .map(|(id, level)| {
                    let end = rng.pick(&["", "", ".", "*", ".*"]);
                    AppRule::new(format!("{}{end}", rng.spelled(id)), *level)
                })
                .collect(),
            ..Policy::default()
        };
        let app = rng.pick(IDS);
        let longest = rules
            .iter()
            .filter(|(id, _)| is_about(id, app))
            .max_by_key(|(id, level)| (id.len(), strictness(*level)))
            .map(|(_, level)| *level);
        let (told, app) = (longest.unwrap_or(mode_level(&policy)), rng.spelled(app));
        let context = format!(
            "seed {seed}: {app} under {:?} {:?}",
            policy.mode, policy.app_rules
        );
        let level = app_level(&policy, &app);
        assert!(
            strictness(level) >= strictness(told),
            "{level:?} for {told:?}, {context}"
        );
        stricter += usize::from(level != told);
        if longest == Some(Denied) {
            denied += 1;
            assert!(check_app(&policy, &app).is_denied(), "{context}");
            assert_eq!(level, Denied, "{context}");
        }
    }
    assert!(denied > 3_000, "only {denied} cases with a denied app");
    assert!(
        stricter > 200,
        "only {stricter} cases where a rule for one app did not free another"
    );
}

#[test]
fn denied_app_rule_behaves_like_the_deny_list() {
    let by_rule = Policy {
        app_rules: vec![AppRule::new("com.examplebank", TrustLevel::Denied)],
        ..Policy::default()
    };
    let mut by_list = Policy::default();
    by_list.denied_apps.push("com.examplebank".to_owned());
    for p in [&by_rule, &by_list] {
        assert!(check_app(p, "com.examplebank.mobile").is_denied());
        assert!(check_app(p, "ExampleBank").is_denied());
        let s = screen(
            "com.examplebank.mobile",
            "Bank",
            vec![button(1, "Accounts")],
        );
        assert!(matches!(evaluate(p, &tap(1), &s, None), Decision::Deny(_)));
        assert!(matches!(
            evaluate(p, &Action::Look, &s, None),
            Decision::Deny(_)
        ));
        // Leaving stays possible.
        assert_eq!(evaluate(p, &Action::PressHome, &s, None), Decision::Allow);
        let home = screen("com.apple.springboard", "Home", vec![]);
        let open = Action::OpenApp {
            app: "com.examplebank.mobile".to_owned(),
        };
        assert!(matches!(evaluate(p, &open, &home, None), Decision::Deny(_)));
        let t = tool(
            "transfer",
            Some("com.examplebank.mobile"),
            RiskCategory::Payment,
        );
        let call = Action::CallTool {
            name: "transfer".to_owned(),
            args: serde_json::json!({}),
        };
        assert!(matches!(
            evaluate(p, &call, &home, Some(&t)),
            Decision::Deny(_)
        ));
    }
    // A more specific rule carves an app out of a denied prefix (deny list entries cannot).
    let carve = Policy {
        app_rules: vec![
            AppRule::new("com.example", TrustLevel::Denied),
            AppRule::new("com.example.notes", TrustLevel::Guarded),
        ],
        ..Policy::default()
    };
    assert!(!check_app(&carve, "com.example.notes").is_denied());
    assert!(check_app(&carve, "com.example.mail").is_denied());
}

#[test]
fn trusted_apps_skip_lower_stakes_categories_only() {
    assert_eq!(
        TRUSTED_ALLOWED,
        &[RiskCategory::SystemSetting, RiskCategory::Unverified]
    );
    let p = Policy {
        app_rules: vec![
            AppRule::new("com.apple.Preferences", TrustLevel::Trusted),
            AppRule::new("com.example.shop", TrustLevel::Trusted),
        ],
        ..Policy::default()
    };
    // A Settings switch: SystemSetting, allowed without asking.
    let s = settings_switch();
    assert_eq!(classify(&tap(2), &s, None), RiskCategory::SystemSetting);
    assert_eq!(evaluate(&p, &tap(2), &s, None), Decision::Allow);
    assert!(matches!(
        evaluate(&Policy::default(), &tap(2), &s, None),
        Decision::Confirm(_)
    ));
    // Unreadable controls in a trusted app run (Georgian "pay"; the German "Bezahlen" that
    // stood here is read as the payment it is now, and asks like "Pay").
    let s = shop(vec![button(1, "გადახდა")]);
    assert_eq!(evaluate(&p, &tap(1), &s, None), Decision::Allow);
    let s = shop(vec![button(1, "Bezahlen")]);
    assert_eq!(
        decision_category(&evaluate(&p, &tap(1), &s, None)),
        Some(RiskCategory::Payment)
    );
    // The keyword net still applies for the high-stakes categories.
    for (lbl, cat) in [
        ("Pay now", RiskCategory::Payment),
        ("Buy Now", RiskCategory::Purchase),
        ("Delete", RiskCategory::Delete),
        ("Change Password", RiskCategory::AccountChange),
        ("Send", RiskCategory::SendMessage),
        ("Post", RiskCategory::PublicPost),
    ] {
        let s = shop(vec![button(1, lbl)]);
        assert_eq!(
            decision_category(&evaluate(&p, &tap(1), &s, None)),
            Some(cat),
            "{lbl}"
        );
    }
    let s = shop(vec![el(1, Role::TextField, "Password")]);
    let typed = Action::Type {
        element: Some(1),
        text: "hunter2".to_owned(),
        submit: false,
    };
    assert_eq!(
        decision_category(&evaluate(&p, &typed, &s, None)),
        Some(RiskCategory::Credential)
    );
}

#[test]
fn first_use_targets_the_app_acted_in() {
    let p = Policy::default();
    let s = shop(vec![button(1, "Next")]);
    assert_eq!(
        first_use_app(&p, &tap(1), &s, None).as_deref(),
        Some("com.example.shop")
    );
    for a in [
        Action::Look,
        Action::Wait { ms: 10 },
        Action::Scroll {
            direction: Direction::Down,
            element: None,
        },
        Action::PressHome,
        Action::OpenApp {
            app: "com.example.mail".to_owned(),
        },
        Action::OpenUrl {
            url: "https://example.com".to_owned(),
        },
    ] {
        assert_eq!(first_use_app(&p, &a, &s, None), None, "{a:?}");
    }
    // Tools act inside their declared app; app-less tools inside none.
    let call = Action::CallTool {
        name: "order".to_owned(),
        args: serde_json::json!({}),
    };
    let t = tool("order", Some("com.example.food"), RiskCategory::Purchase);
    assert_eq!(
        first_use_app(&p, &call, &s, Some(&t)).as_deref(),
        Some("com.example.food")
    );
    let t = tool("order", None, RiskCategory::Purchase);
    assert_eq!(first_use_app(&p, &call, &s, Some(&t)), None);
    // SpringBoard, Trusted apps and a disabled flag never need it.
    let home = screen("com.apple.springboard", "Home", vec![button(1, "Shop")]);
    assert_eq!(first_use_app(&p, &tap(1), &home, None), None);
    let trusted = Policy {
        app_rules: vec![AppRule::new("com.example.shop", TrustLevel::Trusted)],
        ..Policy::default()
    };
    assert_eq!(first_use_app(&trusted, &tap(1), &s, None), None);
    let off = Policy {
        first_use_approval: false,
        ..Policy::default()
    };
    assert_eq!(first_use_app(&off, &tap(1), &s, None), None);

    let req = first_use_request("com.example.shop", Some("Shop"));
    assert_eq!(req.category, RiskCategory::FirstUse);
    assert_eq!(req.summary, "Let Jarvis act in Shop (com.example.shop)?");
    assert_eq!(req.app, "com.example.shop");
    let req = first_use_request("com.example.shop", Some("  "));
    assert_eq!(req.summary, "Let Jarvis act in com.example.shop?");
    // Names from the screen are sanitised.
    let req = first_use_request("com.x", Some("Shop\u{202E}\"evil\""));
    assert!(!req.summary.contains('\u{202E}'));
    // Review pass 41 (F4): a name that is not plain stands in quotes, its own turned into `'`
    // (was unquoted: no quotation mark at all).
    assert_eq!(req.summary, "Let Jarvis act in \"Shop'evil'\" (com.x)?");
}

#[test]
fn an_app_less_tool_follows_the_mode_not_the_foreground_rule() {
    let p = Policy {
        app_rules: vec![AppRule::new("com.apple.Preferences", TrustLevel::Trusted)],
        ..Policy::default()
    };
    let s = settings_switch();
    let call = Action::CallTool {
        name: "set_brightness".to_owned(),
        args: serde_json::json!({"level": 0.2}),
    };
    // Sixteenth review (F7): the number is model text, so the owner's request states it.
    let owner = ["Set the brightness to 0.2"];
    let owned = |t: &ToolSpec| {
        jarvis_safety::evaluate_owned(
            &p,
            &call,
            &s,
            Some(t),
            jarvis_safety::ScreenSource::Typed,
            None,
            &[],
            &owner,
        )
    };
    // A setting changed by a tool that acts in no app is not covered by Settings' trust.
    let t = tool("set_brightness", None, RiskCategory::SystemSetting);
    assert_eq!(
        decision_category(&owned(&t)),
        Some(RiskCategory::SystemSetting)
    );
    // A number the owner did not state asks first, whatever the mode.
    assert_eq!(
        decision_category(&evaluate(&p, &call, &s, Some(&t))),
        Some(RiskCategory::SendMessage)
    );
    // The same tool declared as acting in Settings is.
    let t = tool(
        "set_brightness",
        Some("com.apple.Preferences"),
        RiskCategory::SystemSetting,
    );
    assert_eq!(owned(&t), Decision::Allow);
}
