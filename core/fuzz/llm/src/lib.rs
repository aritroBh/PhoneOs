//! What the targets share: the test models, and a small one that knows a chat template.
//!
//! `JARVIS_LLM_MODELS` names the directory `models.py` filled.

pub mod header;

use std::path::{Path, PathBuf};

use jarvis_llm::{LocalModel, ModelOptions, Request, Template};

/// The template the small model is given.
pub const TEMPLATE: Template = Template::ChatMl;

/// Every vocabulary, with the templates its control tokens are for.
pub const VOCABULARIES: [(&str, &[Template]); 5] = [
    (
        "vocabulary-qwen3.gguf",
        &[Template::ChatMlNoThink, Template::ChatMl],
    ),
    (
        "vocabulary-qwen35.gguf",
        &[Template::ChatMlNoThink, Template::ChatMl],
    ),
    ("vocabulary-gemma4.gguf", &[Template::Gemma4]),
    ("vocabulary-gemma3.gguf", &[Template::Gemma]),
    (
        "vocabulary-llama3.gguf",
        &[Template::ChatMl, Template::Llama3],
    ),
];

/// A file `models.py` made.
pub fn model(name: &str) -> PathBuf {
    let dir = std::env::var_os("JARVIS_LLM_MODELS").expect("JARVIS_LLM_MODELS is set");
    PathBuf::from(dir).join(name)
}

/// The small model `models.py` made, in two parts.
pub struct Parts {
    /// Everything before the weights.
    pub header: Vec<u8>,
    pub weights: Vec<u8>,
}

/// The tiny model with the control tokens of [`TEMPLATE`], so that `LocalModel` takes it.
pub fn small_model() -> Parts {
    let part = |name: &str| std::fs::read(model(name)).expect("models.py has run");
    Parts {
        header: part("small.header"),
        weights: part("small.weights"),
    }
}

/// Weights start at a multiple of this many bytes.
const ALIGNMENT: usize = 32;

/// A file with this header, followed by the weights where a reader looks for them.
pub fn write(path: &Path, header: &[u8], weights: &[u8]) {
    let mut out = Vec::with_capacity(header.len() + ALIGNMENT + weights.len());
    out.extend_from_slice(header);
    out.resize(header.len().next_multiple_of(ALIGNMENT), 0);
    out.extend_from_slice(weights);
    std::fs::write(path, out).expect("the file is written");
}

/// How the small model is opened.
pub fn options(context_tokens: u32) -> ModelOptions {
    ModelOptions {
        context_tokens,
        threads: 1,
        template: TEMPLATE,
        repack_weights: false,
        accelerate_spreads: false,
    }
}

/// What the app does with a file the owner brings: asks what memory it takes, opens it, and
/// lets it write a short reply.
pub fn use_it(path: &Path) {
    let options = options(256);
    let _ = LocalModel::memory_need(path, &options);
    if let Ok(model) = LocalModel::open(path, &options) {
        let _ = model.generate(&Request {
            system: "Tell a story.".to_owned(),
            turns: Vec::new(),
            user: "Lily went to the park".to_owned(),
            grammar: None,
            max_reply_tokens: 2,
            temperature: 0.0,
            seed: 0,
        });
    }
}

/// Asked by the leak detector. A file that llama.cpp's loader refuses while it is being set up
/// leaves the list of tensors behind, once per refused file (llama.cpp's own behaviour).
#[no_mangle]
pub extern "C" fn __lsan_default_suppressions() -> *const std::ffi::c_char {
    c"leak:llama_model_loader::llama_model_loader\n".as_ptr()
}

/// A file of this process that is in memory only.
pub fn scratch(name: &str) -> PathBuf {
    let dir = if Path::new("/dev/shm").is_dir() {
        PathBuf::from("/dev/shm")
    } else {
        std::env::temp_dir()
    };
    dir.join(format!("jarvis-fuzz-{name}-{}.gguf", std::process::id()))
}
