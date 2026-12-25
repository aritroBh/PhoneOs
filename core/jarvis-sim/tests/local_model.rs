//! The simulator with a model in its own process: what the command line says without
//! llama.cpp, and one end-to-end check with a real model.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::sync::{Mutex, MutexGuard, PoisonError};

use jarvis_agent::{action_gbnf_for, parse_model_output, Numbers, Offer, ParseError};
use jarvis_llm::{LocalModel, ModelOptions, Request, Stop, Template};
use jarvis_proto::Action;
use jarvis_sim::cli::main_with;
use serde_json::Value;

/// One model at a time. Each has a thread for every core, and they wait for each other without
/// sleeping: two models at once took three seconds for a token instead of a fiftieth.
fn alone() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

fn cli(args: &[&str]) -> (i32, String, String) {
    let args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = main_with(&args, &mut out, &mut err);
    (
        code,
        String::from_utf8(out).unwrap(),
        String::from_utf8(err).unwrap(),
    )
}

#[test]
fn a_build_without_llama_cpp_says_so() {
    if jarvis_llm::built_in() {
        return;
    }
    for command in [
        &["eval", "builtin", "--filter", "wifi"][..],
        &["run", "--task", "Turn off Wi-Fi"],
    ] {
        let (code, _, err) = cli(&[command, &["--model-file", "/some/model.gguf"]].concat());
        assert_eq!(code, 2);
        assert!(err.contains("--features jarvis-llm/llama"), "{err}");
    }
}

#[test]
fn options_that_make_no_sense_are_refused_before_a_model_is_opened() {
    for (args, reason) in [
        (
            &["--model-file", "x.gguf", "--template", "jinja"][..],
            "chatml-no-think",
        ),
        (
            &["--model-file", "x.gguf", "--threads", "two"],
            "expects a number",
        ),
        (
            &[
                "--model-file",
                "x.gguf",
                "--model-url",
                "http://localhost/v1",
            ],
            "mutually exclusive",
        ),
        (&["--template", "gemma"], "belongs to --model-file"),
        (&["--threads", "2"], "belongs to --model-file"),
        (&["--repack"], "belongs to --model-file"),
    ] {
        let (code, _, err) = cli(&[&["eval", "builtin"][..], args].concat());
        assert_eq!(code, 2, "{args:?}");
        assert!(err.contains(reason), "{args:?}: {err}");
    }
}

const TASKS: [&str; 3] = ["wifi_off", "notes_find", "login_hands_over"];
/// Fewer tokens than the core's system prompt has with any tokeniser.
const SYSTEM_PROMPT: u64 = 500;

/// Three scripted tasks with a real model, through everything there is but the phone: the
/// session's prompts, the engine, the grammar, the parser. A model this small may fail a task;
/// what must hold is that each reply has the form the parser reads, that nothing evaluates the
/// system prompt twice, and that nothing aborts.
///
/// ```text
/// JARVIS_LLM_MODELS=DIR cargo test --release -p jarvis-sim --features jarvis-llm/llama \
///     --test local_model -- --ignored --nocapture
/// ```
#[test]
#[ignore = "needs llama.cpp and a model file: .github/workflows/llm.yml"]
fn three_tasks_through_the_engine() {
    let _alone = alone();
    let dir = std::env::var("JARVIS_LLM_MODELS").expect("JARVIS_LLM_MODELS names the models");
    // One model that can forget its tail and one that has to be put back to a saved state.
    for model in ["Qwen3-0.6B-Q4_K_M.gguf", "Qwen3.5-0.8B-UD-Q3_K_XL.gguf"] {
        let file = format!("{dir}/{model}");
        let mut later_steps = 0;
        for task in TASKS {
            let (code, out, err) = cli(&[
                "eval",
                "builtin",
                "--filter",
                task,
                "--json",
                "--model-file",
                &file,
                "--max-steps",
                "6",
            ]);
            assert_eq!(code, 0, "{err}");
            // One task's result, then the totals.
            let lines: Vec<Value> = out
                .lines()
                .map(|l| serde_json::from_str(l).unwrap())
                .collect();
            assert_eq!(lines.len(), 2, "{task} names more than one task");
            let result = &lines[0];
            println!("{model} {task}: {}", result["status"]);
            let calls = result["calls"].as_array().unwrap();
            let replies = result["transcript"]["replies"].as_array().unwrap();
            // Every call was answered, and counted.
            assert!(!replies.is_empty(), "{result}");
            assert_eq!(
                replies.len() as u64,
                result["model_calls"].as_u64().unwrap()
            );
            assert_eq!(calls.len(), replies.len());
            for (step, (call, reply)) in calls.iter().zip(replies).enumerate() {
                let reply = reply.as_str().unwrap();
                println!("  {call} {reply}");
                // A text copied from the prompt's example ("text":"<text>") has the right form;
                // no grammar can keep a model from writing it, and the parser refuses it.
                match parse_model_output(reply) {
                    Ok(_) | Err(ParseError::Placeholder { .. }) => {}
                    Err(e) => panic!("{e}: {reply}"),
                }
                let count = |what: &str| call[what].as_u64().unwrap();
                let reused = count("prompt_tokens") - count("evaluated_tokens");
                if step == 0 {
                    assert_eq!(reused, 0);
                } else {
                    assert!(
                        reused > SYSTEM_PROMPT,
                        "{model} {task} step {step}: {reused}"
                    );
                    later_steps += 1;
                }
            }
        }
        assert!(
            later_steps >= 3,
            "{model}: only {later_steps} steps after a first"
        );
    }
}

/// llama.cpp's own reading of the core's grammar against the core's parser: a model that
/// chooses almost at random goes into every corner of the grammar. Each reply that comes to
/// its end is an action on an element the screen has, and none is refused.
#[test]
#[ignore = "needs llama.cpp and a model file: .github/workflows/llm.yml"]
fn whatever_the_grammar_lets_a_model_write_is_read() {
    let _alone = alone();
    let dir = std::env::var("JARVIS_LLM_MODELS").expect("JARVIS_LLM_MODELS names the models");
    let options = ModelOptions {
        context_tokens: 512,
        threads: 0,
        template: Template::ChatMlNoThink,
        repack_weights: false,
        accelerate_spreads: false,
    };
    let file = std::path::Path::new(&dir).join("Qwen3-0.6B-Q4_K_M.gguf");
    let model = LocalModel::open(&file, &options).unwrap();
    // Not held to what iOS allows an app in the background: with its rests this takes minutes.
    model.set_in_front(true);
    let mut finished = 0;
    for (elements, seeds) in [(3, 0..12), (150, 12..24)] {
        let offer = Offer {
            elements: Numbers::up_to(elements),
            tools: true,
            vision: true,
            picture: true,
            thought: true,
        };
        for seed in seeds {
            let request = Request {
                system: "You operate a phone.".to_owned(),
                turns: Vec::new(),
                user: "What next?".to_owned(),
                grammar: Some(action_gbnf_for(&offer)),
                max_reply_tokens: 120,
                temperature: 2.5,
                seed,
            };
            let reply = model.generate(&request).unwrap();
            println!("{elements} {seed} {:?} {}", reply.stop, reply.text);
            if reply.stop != Stop::EndOfReply {
                continue;
            }
            finished += 1;
            let action = parse_model_output(&reply.text)
                .unwrap_or_else(|e| panic!("{e}: {}", reply.text))
                .action;
            let element = match action {
                Action::Tap { element }
                | Action::LongPress { element, .. }
                | Action::Clear { element } => Some(element),
                Action::Type { element, .. }
                | Action::Scroll { element, .. }
                | Action::Swipe { element, .. } => element,
                _ => None,
            };
            assert!(
                element.is_none_or(|n| (1..=elements).contains(&n)),
                "{}",
                reply.text
            );
        }
    }
    assert!(finished >= 12, "only {finished} replies came to their end");
}
