//! The public object with real models, the way the app uses it. See `src/llama/tests.rs` for
//! where the files come from.
#![cfg(feature = "llama")]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use jarvis_llm::{
    built_in, LlmError, LocalModel, ModelOptions, PrefixReuse, Request, Stop, Template,
};

/// Long enough for any machine; reached only when something is wrong.
const PATIENCE: Duration = Duration::from_secs(120);

fn path(name: &str) -> PathBuf {
    let dir = std::env::var_os("JARVIS_LLM_MODELS")
        .expect("set JARVIS_LLM_MODELS to the directory scripts/fetch-test-models.py filled");
    PathBuf::from(dir).join(name)
}

const QWEN3: &str = "Qwen3-0.6B-Q4_K_M.gguf";
const QWEN35: &str = "Qwen3.5-0.8B-UD-Q3_K_XL.gguf";

const SYSTEM: &str = "You are a helpful assistant.";

fn options(template: Template) -> ModelOptions {
    ModelOptions {
        context_tokens: 1_024,
        threads: 1,
        template,
        repack_weights: false,
        accelerate_spreads: false,
    }
}

fn ask(user: &str) -> Request {
    Request {
        turns: Vec::new(),
        system: SYSTEM.to_owned(),
        user: user.to_owned(),
        grammar: None,
        max_reply_tokens: 24,
        temperature: 0.0,
        seed: 0,
    }
}

#[test]
fn an_open_model_says_what_it_is_and_answers() {
    assert!(built_in());
    for (name, architecture, reuse) in [
        (QWEN3, "qwen3", PrefixReuse::Truncate),
        (QWEN35, "qwen35", PrefixReuse::SavedState),
    ] {
        let model = LocalModel::open(&path(name), &options(Template::FromFile)).unwrap();
        let info = model.info();
        assert_eq!(info.architecture, architecture);
        assert_eq!(info.prefix_reuse, reuse);
        assert_eq!(info.template, Template::ChatMlNoThink);
        assert!(info.name.starts_with("Qwen3"), "{info:?}");
        assert!((500_000_000..900_000_000).contains(&info.parameters));
        assert!(info.trained_context_tokens >= 32_768);

        let warmed = model.warm_up(SYSTEM).unwrap();
        assert!(warmed > 5);
        let r = model
            .generate(&ask("What is the capital of France?"))
            .unwrap();
        assert!(r.text.contains("Paris"), "{r:?}");
        assert_eq!((r.stop, r.reused_tokens), (Stop::EndOfReply, warmed));
        assert!(r.prompt_tokens > r.reused_tokens && r.reply_tokens > 0);
    }
}

#[test]
fn options_the_model_cannot_have_are_refused_with_the_reason() {
    let open = |change: &dyn Fn(&mut ModelOptions)| {
        let mut o = options(Template::FromFile);
        change(&mut o);
        match LocalModel::open(&path(QWEN3), &o) {
            Err(LlmError::Unsupported { reason }) => reason,
            other => panic!("{other:?}"),
        }
    };
    assert!(open(&|o| o.context_tokens = 0).contains("256 to 40960"));
    assert!(open(&|o| o.context_tokens = 40_961).contains("40961"));
    assert!(open(&|o| o.context_tokens = u32::MAX).contains("40960"));
    assert!(open(&|o| o.threads = 10_000).contains("threads"));
    assert!(open(&|o| o.template = Template::Gemma).contains("<start_of_turn>"));
    assert!(open(&|o| o.template = Template::Llama3).contains("<|start_header_id|>"));
    // A model whose own template is none of the known ones, or that has none.
    let tiny = LocalModel::open(&path("stories260K.gguf"), &options(Template::FromFile));
    assert!(
        matches!(tiny, Err(LlmError::Unsupported { .. })),
        "{tiny:?}"
    );
    let missing = LocalModel::open(&path("missing.gguf"), &options(Template::FromFile));
    assert!(
        matches!(missing, Err(LlmError::BadFile { .. })),
        "{missing:?}"
    );
}

/// Cancelled from another thread in the middle of a long call, with another call waiting:
/// both end, and the model is as good as before.
#[test]
fn cancel_ends_what_has_begun_and_nothing_later() {
    let model = LocalModel::open(&path(QWEN3), &options(Template::FromFile)).unwrap();
    let long = Request {
        // Cannot end for hundreds of tokens.
        grammar: Some("root ::= [a-z ]{1999}".to_owned()),
        max_reply_tokens: 900,
        ..ask("Tell me a very long story.")
    };
    let (sender, results) = mpsc::channel();
    thread::scope(|s| {
        for _ in 0..2 {
            let (sender, model, long) = (sender.clone(), &model, &long);
            s.spawn(move || sender.send(model.generate(long)).unwrap());
        }
        // Time for the first to get into its reply. On a machine so slow that a call has not
        // even begun by then, the first `cancel` misses it and a later one does not.
        thread::sleep(Duration::from_millis(500));
        let mut ended = Vec::new();
        let begun = Instant::now();
        while ended.len() < 2 {
            assert!(begun.elapsed() < PATIENCE, "still running");
            model.cancel();
            ended.extend(results.recv_timeout(Duration::from_millis(50)));
        }
        assert_eq!(ended, [Err(LlmError::Cancelled), Err(LlmError::Cancelled)]);
    });
    let r = model
        .generate(&ask("What is the capital of Italy?"))
        .unwrap();
    assert!(r.text.contains("Rome"), "{r:?}");
}

/// Callers from several threads each get the answer they get alone. With a saved state a reply
/// depends on nothing but its request, so the texts are the same to the letter.
#[test]
fn callers_take_turns() {
    let model = LocalModel::open(&path(QWEN35), &options(Template::FromFile)).unwrap();
    let questions = ["France", "Italy", "Spain"]
        .map(|country| ask(&format!("What is the capital of {country}?")));
    let alone = questions
        .each_ref()
        .map(|q| model.generate(q).unwrap().text);
    assert!(
        alone[0].contains("Paris") && alone[1].contains("Rome"),
        "{alone:?}"
    );
    thread::scope(|s| {
        for (question, alone) in questions.iter().zip(&alone) {
            let model = &model;
            s.spawn(move || {
                for _ in 0..2 {
                    assert_eq!(&model.generate(question).unwrap().text, alone);
                }
            });
        }
    });
}

/// The app calls from threads with small stacks.
#[test]
fn a_small_stack_is_enough() {
    let r = thread::Builder::new()
        .stack_size(128 * 1024)
        .spawn(|| {
            let model = LocalModel::open(&path(QWEN35), &options(Template::FromFile))?;
            model.generate(&ask("What is the capital of France?"))
        })
        .unwrap()
        .join()
        .unwrap();
    assert!(r.unwrap().text.contains("Paris"));
}

/// On a Mac as on an iPhone: Accelerate is built in, and stays on the thread of the call unless
/// it is allowed to spread.
#[cfg(target_vendor = "apple")]
#[test]
fn accelerate_is_there_and_keeps_to_one_thread() {
    for spreads in [false, true] {
        let options = ModelOptions {
            accelerate_spreads: spreads,
            ..options(Template::FromFile)
        };
        let model = LocalModel::open(&path(QWEN3), &options).unwrap();
        let info = &model.info().system_info;
        assert!(info.contains("devices: BLAS"), "{info}");
        assert_eq!(
            info.contains("Accelerate on one thread"),
            !spreads,
            "{info}"
        );
    }
}
