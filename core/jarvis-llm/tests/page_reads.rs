//! Weights that the system took away are read again, and the reply says so. In a file of its
//! own, because the whole process is counted; Linux only, because of how they are taken away.
#![cfg(all(feature = "llama", target_os = "linux"))]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
// One call of the system, to take the pages of a mapped file away.
#![allow(unsafe_code)]

use std::path::{Path, PathBuf};

use jarvis_llm::{LocalModel, ModelOptions, Request, Template};

/// A copy of a file for this test alone, gone afterwards. Pages that another process has mapped
/// too are not taken away.
struct Copied(PathBuf);

impl Copied {
    fn new(file: &Path) -> Self {
        let copy = Self(file.with_extension(format!("{}.copy", std::process::id())));
        std::fs::copy(file, &copy.0).unwrap();
        // Nor are pages that still have to be written.
        std::fs::File::open(&copy.0).unwrap().sync_all().unwrap();
        copy
    }
}

impl Drop for Copied {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Does to the mapped file what a system does that is short of memory. Returns the bytes.
fn take_away(file: &Path) -> usize {
    let maps = std::fs::read_to_string("/proc/self/maps").unwrap();
    let file = file.canonicalize().unwrap();
    let mut bytes = 0;
    for line in maps.lines().filter(|l| l.ends_with(file.to_str().unwrap())) {
        let (from, to) = line.split_once(' ').unwrap().0.split_once('-').unwrap();
        let at = |text| usize::from_str_radix(text, 16).unwrap();
        let (from, size) = (at(from), at(to) - at(from));
        // SAFETY: the range is mapped, from a file nobody changes; its pages stay valid and
        // are only read from the file again when they are used.
        let done = unsafe { libc::madvise(from as *mut _, size, libc::MADV_PAGEOUT) };
        assert_eq!(done, 0, "{}", std::io::Error::last_os_error());
        bytes += size;
    }
    bytes
}

#[test]
fn a_reply_counts_the_waits_for_weights_that_were_taken_away() {
    let dir = std::env::var_os("JARVIS_LLM_MODELS")
        .expect("set JARVIS_LLM_MODELS to the directory scripts/fetch-test-models.py filled");
    let file = Copied::new(&PathBuf::from(dir).join("Qwen3-0.6B-Q4_K_M.gguf"));
    let model = LocalModel::open(
        &file.0,
        &ModelOptions {
            context_tokens: 512,
            threads: 2,
            template: Template::FromFile,
            repack_weights: false,
            accelerate_spreads: false,
        },
    )
    .unwrap();
    model.set_in_front(true);
    let reads = |user: &str| {
        let request = Request {
            turns: Vec::new(),
            system: "Answer with one word.".to_owned(),
            user: user.to_owned(),
            grammar: None,
            max_reply_tokens: 4,
            temperature: 0.0,
            seed: 0,
        };
        model.generate(&request).unwrap().page_reads
    };
    reads("What is above us?");
    let at_rest = reads("What is below us?");
    assert!(take_away(&file.0) > 300 << 20);
    let short_of_memory = reads("What is beside us?");
    let again_at_rest = reads("What is behind us?");
    println!("{at_rest}, then {short_of_memory}, then {again_at_rest}");
    // The system reads ahead, in pieces of 128 KB and more, so not every page is waited for.
    assert!(short_of_memory > 100, "{short_of_memory}");
    assert!(at_rest < 10 && again_at_rest < short_of_memory / 10);
}
