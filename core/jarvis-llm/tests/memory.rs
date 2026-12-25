//! How much memory a model says it needs and how much it then takes. In a file of its own,
//! because it reads the memory of the whole process; Linux only, because of how it does.
#![cfg(all(feature = "llama", target_os = "linux"))]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use jarvis_llm::{LocalModel, ModelOptions, Request, Template};

/// Memory of the process that no file stands behind, in bytes. An iPhone counts about the
/// same against an app.
fn own() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap();
    let line = status.lines().find(|l| l.starts_with("RssAnon:")).unwrap();
    let kb: u64 = line.split_whitespace().nth(1).unwrap().parse().unwrap();
    kb * 1024
}

#[test]
fn a_model_takes_about_what_it_said_it_needs() {
    let dir = std::env::var_os("JARVIS_LLM_MODELS")
        .expect("set JARVIS_LLM_MODELS to the directory scripts/fetch-test-models.py filled");
    let dir = PathBuf::from(dir);
    // One model that keeps a common start and one that has a state saved.
    for (name, repack_weights) in [
        ("Qwen3.5-0.8B-UD-Q3_K_XL.gguf", false),
        ("Qwen3-0.6B-Q4_K_M.gguf", false),
        ("Qwen3-0.6B-Q4_K_M.gguf", true),
    ] {
        let path = dir.join(name);
        let options = ModelOptions {
            context_tokens: 4_096,
            threads: 2,
            template: Template::FromFile,
            repack_weights,
            accelerate_spreads: false,
        };
        let need = LocalModel::memory_need(&path, &options).unwrap();
        let file = std::fs::metadata(&path).unwrap().len();
        // The weights are nearly all of the file, whether mapped or copied.
        let weights = need.mapped_bytes + need.repacked_bytes;
        assert!(weights <= file && weights > file / 10 * 9, "{need:?}");
        assert_eq!(need.repacked_bytes > 0, repack_weights, "{need:?}");

        // Asking reserved nothing: what is there before the model is opened stays small.
        let before = own();
        assert!(before < 200 << 20, "{before} bytes before");
        let model = LocalModel::open(&path, &options).unwrap();
        model.set_in_front(true);
        model
            .generate(&Request {
                turns: Vec::new(),
                system: "Use only numbers listed on the screen. ".repeat(20),
                user: "[1] Button \"Wi-Fi\"".to_owned(),
                grammar: None,
                max_reply_tokens: 2,
                temperature: 0.0,
                seed: 0,
            })
            .unwrap();
        // All that is there, not only what was added: most of what the model before gave back
        // is used again.
        let (needs, takes) = (need.counted_bytes(), own());
        println!("{name}, repack {repack_weights}: {need:?}, takes {takes}");
        // Room is made for the largest evaluation there can be, and memory that is never
        // touched is not taken: with a library for matrix products that is a fifth.
        let near = needs / 100 * 70..needs / 100 * 125;
        assert!(near.contains(&takes), "needs {needs}, takes {takes}");
    }
}
