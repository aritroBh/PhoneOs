//! What Jarvis comes with, so that the first day does not begin with empty lists: a few skills,
//! and two workflows to start from. They work in Apple's own apps and need no account, and none of
//! them sends, buys or deletes anything. Each one runs on the simulated phone
//! (`jarvis-sim/tests/built_in.rs`).
//!
//! A built-in skill is held to every rule of the owner's own ones, and to more:
//!
//! - It stays inside its one app.
//! - Its instructions are Jarvis's words and never count as the owner's
//!   (`SkillContext::not_owners_words`).
//! - It is taken only for exactly one of its phrases, and only where nothing of the owner's own has
//!   the same phrase (`match_task`, `resolve_utterance`).
//!
//! What it must not do is take a request that an ordinary task does better. So no phrase has a
//! `{slot}`: one takes whatever stands in its place ("cancel my 10" in "cancel my 10 minute
//! timer", "tomorrow and text it to Anna" for a day), and the skill, held to its app, could not do
//! the rest. A value is asked for instead.

use crate::{Condition, Skill, SkillKind, SkillParam, Step, Trigger, Workflow};

fn skill(
    (id, name): (&str, &str),
    summary: &str,
    triggers: &[&str],
    params: &[(&str, &str)],
    app: &str,
    instructions: &str,
) -> Skill {
    Skill {
        id: id.to_owned(),
        name: name.to_owned(),
        summary: summary.to_owned(),
        kind: SkillKind::BuiltIn,
        triggers: triggers.iter().map(|&t| t.to_owned()).collect(),
        params: params
            .iter()
            .map(|&(name, description)| SkillParam {
                name: name.to_owned(),
                description: description.to_owned(),
                required: true,
            })
            .collect(),
        apps: vec![app.to_owned()],
        confine_to_apps: true,
        instructions: instructions.to_owned(),
        ..Skill::default()
    }
}

/// The skills Jarvis comes with. The app puts them into a store that is new; from then on the
/// owner may switch them off or remove them.
///
/// Their ids hold `--`, which no name turns into: a skill of the owner's that comes back from a
/// backup never meets one of these under its id.
///
/// Words like "else", "if" or "once" in the instructions would keep Jarvis from learning the steps
/// (`jarvis_memory`'s moving words), and where the summary and the phrase say it all there are
/// none: the skill then shares what was learned from the same words without it.
#[must_use]
pub fn built_in_skills() -> Vec<Skill> {
    vec![
        skill(
            ("jarvis--timer", "Set a timer"),
            "Starts a timer in Clock",
            &["set a timer", "start a timer"],
            &[("minutes", "How many minutes")],
            "com.apple.mobiletimer",
            "Start one timer of exactly that many minutes. Then say how long it runs.",
        ),
        skill(
            ("jarvis--list", "Add to a list"),
            "Puts something on one of your lists in Reminders",
            &[
                "add something to a list",
                "add to a list",
                "put something on a list",
            ],
            &[
                ("item", "What goes on the list"),
                ("list", "The name of the list"),
            ],
            "com.apple.reminders",
            "Add the item as one reminder, in exactly those words, to the list with that name. Make \
             no list: say so when there is none with that name.",
        ),
        skill(
            ("jarvis--my-day", "My day"),
            "Says what is in your calendar today",
            &[
                "what's on my calendar today",
                "what is on my calendar today",
                "what's in my calendar today",
                "what is in my calendar today",
                "what does my day look like",
            ],
            &[],
            "com.apple.mobilecal",
            "Say what is in the calendar today, with the times, or that nothing is. Change nothing.",
        ),
        skill(
            ("jarvis--dark-mode", "Dark Mode"),
            "Switches the iPhone to dark colours",
            &["turn on dark mode"],
            &[],
            "com.apple.Preferences",
            "",
        ),
    ]
}

/// Workflows to start from. The app opens one in its form; nothing is kept before the owner has
/// looked at it and saves it.
#[must_use]
pub fn workflow_templates() -> Vec<Workflow> {
    let task = |text: &str| Step::RunTask {
        text: text.to_owned(),
        on_screen: false,
    };
    let notify = |text: &str| Step::Notify {
        text: text.to_owned(),
        with_result: false,
    };
    vec![
        Workflow {
            id: "good-night".to_owned(),
            name: "Good night".to_owned(),
            trigger: Trigger::Phrase {
                text: "good night".to_owned(),
            },
            steps: vec![
                task("Turn on Dark Mode"),
                // Not "tomorrow": after midnight that would be a day late.
                task("Wake me up at 7"),
                notify("Dark Mode is on, and the alarm rings at 7."),
            ],
            ..Workflow::default()
        },
        Workflow {
            id: "shopping-list".to_owned(),
            name: "Shopping list".to_owned(),
            trigger: Trigger::Manual,
            steps: vec![
                Step::AskOwner {
                    question: "Do you need milk?".to_owned(),
                },
                Step::StopUnless {
                    condition: Condition::OwnerSaidYes,
                },
                task("Add milk to my Groceries list in Reminders"),
                notify("Milk is on the list."),
            ],
            ..Workflow::default()
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{resolve_utterance, Resolution, SkillStore, WorkflowStore};
    use std::collections::BTreeMap;

    fn store() -> SkillStore {
        let mut store = SkillStore::new();
        for skill in built_in_skills() {
            store.add(skill).unwrap();
        }
        store
    }

    fn decided(skills: &SkillStore, workflows: &WorkflowStore, text: &str) -> Resolution {
        resolve_utterance(skills, workflows, text).resolution
    }

    #[test]
    fn each_is_valid_and_each_phrase_runs_its_skill() {
        let store = store();
        for skill in built_in_skills() {
            assert!(skill.enabled && skill.confine_to_apps && skill.apps.len() == 1);
            assert!(skill.id.contains("--") && store.unique_id(&skill.id) != skill.id);
            for phrase in &skill.triggers {
                assert!(
                    !phrase.contains('{'),
                    "{phrase} takes what it does not know"
                );
                match decided(&store, &WorkflowStore::new(), phrase) {
                    Resolution::RunSkill(m) => {
                        assert_eq!(m.skill_id, skill.id, "{phrase}");
                        assert_eq!(m.missing.len(), skill.params.len(), "{phrase}");
                    }
                    other => panic!("{phrase}: {other:?}"),
                }
            }
        }
        for workflow in workflow_templates() {
            workflow.validate().unwrap();
        }
    }

    /// The owner's skill or workflow with the same phrase is the one that is meant, without a
    /// question; words that are only like the phrase are an ordinary task.
    #[test]
    fn the_owners_own_goes_first() {
        let none = WorkflowStore::new();
        let mut skills = store();
        for like in ["turn on dark mode tonight", "set a tea timer"] {
            assert_eq!(decided(&skills, &none, like), Resolution::NoMatch, "{like}");
        }

        let mut workflows = WorkflowStore::new();
        let evening = Workflow {
            id: "evening".to_owned(),
            name: "Evening".to_owned(),
            trigger: Trigger::Phrase {
                text: "turn on dark mode".to_owned(),
            },
            ..workflow_templates().remove(0)
        };
        workflows.upsert(evening, 1).unwrap();
        assert_eq!(
            decided(&skills, &workflows, "Turn on Dark Mode"),
            Resolution::RunWorkflow {
                workflow_id: "evening".to_owned()
            }
        );

        let own = |id: &str, phrase: &str| Skill {
            id: id.to_owned(),
            name: id.to_owned(),
            kind: SkillKind::Written,
            triggers: vec![phrase.to_owned()],
            ..Skill::default()
        };
        // One that is only like the words does not stand in the way of the exact phrase.
        skills.add(own("tea", "set a tea timer")).unwrap();
        skills.add(own("dark", "turn on dark mode")).unwrap();
        for (text, id) in [
            ("set a timer", "jarvis--timer"),
            ("turn on dark mode", "dark"),
        ] {
            match decided(&skills, &none, text) {
                Resolution::RunSkill(m) => assert_eq!(m.skill_id, id, "{text}"),
                other => panic!("{text}: {other:?}"),
            }
        }
    }

    #[test]
    fn its_instructions_are_not_the_owners_words_until_the_owner_has_made_them_so() {
        let mut store = store();
        let id = "jarvis--my-day";
        let words = |store: &SkillStore| {
            let skill = store.get(id).unwrap();
            skill.context(BTreeMap::new()).unwrap().not_owners_words
        };
        assert!(words(&store));
        store.set_kind(id, SkillKind::Written, 1).unwrap();
        assert!(!words(&store), "saved by the owner");
    }
}
