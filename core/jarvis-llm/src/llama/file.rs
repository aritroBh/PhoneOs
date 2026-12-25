//! A model file and its vocabulary.

use std::ffi::{c_char, CStr, CString};
use std::io::Read;
use std::path::Path;
use std::ptr;
use std::sync::Arc;

use llama_cpp_sys_2 as sys;

use super::log;
use super::shim::{self, Message};
use crate::backend::{Token, Vocabulary};
use crate::types::{LlmError, PrefixReuse};

/// What a token is to the engine.
#[derive(Clone, Copy, Default)]
pub(super) struct Kind {
    pub protocol: bool,
    pub end: bool,
}

/// What a model file is opened for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Purpose {
    /// To evaluate it.
    Run {
        /// With a copy of the weights that is rearranged for speed.
        repack: bool,
    },
    /// To ask how much memory that would take. The weights are not read.
    Measure {
        /// As above.
        repack: bool,
    },
    /// To split texts into tokens.
    #[cfg(any(test, feature = "fuzz"))]
    Vocabulary,
}

/// A loaded model file.
pub(crate) struct ModelFile {
    pub(super) model: *mut sys::llama_model,
    /// Shared with every context over this model: they must be gone before it.
    pub(super) in_use: Arc<()>,
    pub(super) vocab: *const sys::llama_vocab,
    /// One entry per token of the vocabulary.
    pub(super) kinds: Vec<Kind>,
    longest_token: usize,
    start: Option<Token>,
    /// One token for each byte but zero, or nothing when the vocabulary lacks some.
    pub(super) bytes: Vec<Token>,
}

/// What a model file says about itself.
#[derive(Debug, Clone)]
pub(crate) struct Facts {
    pub name: String,
    pub architecture: String,
    pub parameters: u64,
    pub trained_context_tokens: u32,
    /// The file's own chat template, a Jinja program.
    pub chat_template: Option<String>,
    pub prefix_reuse: PrefixReuse,
}

impl ModelFile {
    /// Opens a file.
    pub fn open(path: &Path, purpose: Purpose) -> Result<Self, LlmError> {
        let c_path = readable(path)?;
        log::take_over();

        // SAFETY: returns a plain struct.
        let mut params = unsafe { sys::llama_model_default_params() };
        // The processor only: see the crate's documentation.
        params.n_gpu_layers = 0;
        // The file is mapped, not read into memory of the app's own: the system may drop its
        // pages again without writing them anywhere.
        params.load_mode = sys::LLAMA_LOAD_MODE_MMAP;
        // llama.cpp asks the system to read the whole file at the start, but for tables of which
        // a token needs one row: those of Gemma 4 come in as they are used. (Left to itself it
        // does so only from 4 GB on. E4B's table is 2.3 of the file's 5.2 GB, and twenty steps
        // use 5 MB of it.)
        params.lazy_mode = sys::LLAMA_LAZY_MODE_ON;
        // Weights rearranged for speed are a second copy, in memory of the app's own.
        params.use_extra_bufts = matches!(
            purpose,
            Purpose::Run { repack: true } | Purpose::Measure { repack: true }
        );
        if matches!(purpose, Purpose::Measure { .. }) {
            // Everything is laid out as it would be and nothing is read or reserved.
            params.no_alloc = true;
            params.load_mode = sys::LLAMA_LOAD_MODE_NONE;
        }
        #[cfg(any(test, feature = "fuzz"))]
        if purpose == Purpose::Vocabulary {
            params.vocab_only = true;
        }
        let mut message = Message::new();
        let (error, size) = message.parts();
        // SAFETY: `c_path` is a zero-ended string that lives through the call, and `error`
        // has room for `size` bytes.
        let model = unsafe { shim::jarvis_llm_load(c_path.as_ptr(), params, error, size) };
        if model.is_null() {
            return Err(refused(&message.thrown().unwrap_or_else(log::last)));
        }
        let mut this = Self {
            model,
            in_use: Arc::new(()),
            // SAFETY: `model` was just returned by the load and is not null; the vocabulary
            // belongs to it.
            vocab: unsafe { sys::llama_model_get_vocab(model) },
            kinds: Vec::new(),
            longest_token: 1,
            start: None,
            bytes: Vec::new(),
        };
        // Every question about a token is asserted when there are none: a model of sound or of
        // pictures, which llama.cpp opens like any other.
        // SAFETY: the vocabulary belongs to the model that was just loaded.
        if unsafe { sys::llama_vocab_type(this.vocab) } == sys::LLAMA_VOCAB_TYPE_NONE {
            return Err(LlmError::Unsupported {
                reason: "a model without a vocabulary, which writes no text".to_owned(),
            });
        }
        this.check_numbers()?;
        this.read_vocabulary();
        Ok(this)
    }

    /// Refuses what llama.cpp asserts only while it evaluates a prompt, on a thread of its own
    /// (found by fuzzing): the small number that keeps a division from being one by zero.
    fn check_numbers(&self) -> Result<(), LlmError> {
        let architecture = self.meta("general.architecture").unwrap_or_default();
        for key in ["layer_norm_rms_epsilon", "layer_norm_epsilon"] {
            let key = format!("{architecture}.attention.{key}");
            if let Some(value) = self.meta(&key).filter(|v| v.starts_with('-') || v == "nan") {
                return Err(LlmError::BadFile {
                    reason: format!("{key} is {value}"),
                });
            }
        }
        Ok(())
    }

    /// What the file says about the model; an error for a kind of model the engine cannot run.
    pub fn facts(&self) -> Result<Facts, LlmError> {
        // SAFETY: `self.model` is a loaded model, here and in every block below.
        let (encoder, diffusion) = unsafe {
            (
                sys::llama_model_has_encoder(self.model),
                sys::llama_model_is_diffusion(self.model),
            )
        };
        if encoder || diffusion {
            return Err(LlmError::Unsupported {
                reason: "a model that does not write its reply token by token".to_owned(),
            });
        }
        let architecture = self.meta("general.architecture").unwrap_or_default();
        // SAFETY: as above.
        let (recurrent, hybrid, window) = unsafe {
            (
                sys::llama_model_is_recurrent(self.model),
                sys::llama_model_is_hybrid(self.model),
                sys::llama_model_n_swa(self.model),
            )
        };
        let template = {
            // SAFETY: as above; a null name asks for the default template.
            let p = unsafe { sys::llama_model_chat_template(self.model, ptr::null()) };
            // SAFETY: when not null, a zero-ended string the model owns.
            (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned())
        };
        Ok(Facts {
            name: self
                .meta("general.name")
                .filter(|n| !n.trim().is_empty())
                .unwrap_or_else(|| architecture.clone()),
            architecture,
            // SAFETY: as above.
            parameters: unsafe { sys::llama_model_n_params(self.model) },
            // SAFETY: as above.
            trained_context_tokens: u32::try_from(unsafe {
                sys::llama_model_n_ctx_train(self.model)
            })
            .unwrap_or(0),
            chat_template: template,
            prefix_reuse: if recurrent || hybrid || window > 0 {
                PrefixReuse::SavedState
            } else {
                PrefixReuse::Truncate
            },
        })
    }

    /// A text value of the file's metadata, at most 255 bytes of it.
    fn meta(&self, key: &str) -> Option<String> {
        let key = CString::new(key).ok()?;
        let mut value = [0u8; 256];
        // SAFETY: `key` is zero-ended; the call writes at most `value.len()` bytes, the last
        // of them a zero.
        let n = unsafe {
            sys::llama_model_meta_val_str(
                self.model,
                key.as_ptr(),
                value.as_mut_ptr().cast::<c_char>(),
                value.len(),
            )
        };
        if n < 0 {
            return None;
        }
        let text = CStr::from_bytes_until_nul(&value).ok()?;
        Some(text.to_string_lossy().into_owned())
    }

    /// Reads what every token is, once: asked for each token of each prompt and reply.
    fn read_vocabulary(&mut self) {
        // SAFETY: `self.vocab` belongs to the loaded model, here and in every block below.
        let count = unsafe { sys::llama_vocab_n_tokens(self.vocab) };
        let special = sys::LLAMA_TOKEN_ATTR_CONTROL
            | sys::LLAMA_TOKEN_ATTR_UNKNOWN
            | sys::LLAMA_TOKEN_ATTR_UNUSED;
        let mut single = [None; 256];
        for token in 0..count {
            // SAFETY: as above, and `token` is below the count.
            let (attributes, end) = unsafe {
                (
                    sys::llama_vocab_get_attr(self.vocab, token),
                    sys::llama_vocab_is_eog(self.vocab, token),
                )
            };
            let bytes = self.bytes(token);
            // Tokens a vocabulary's makers added to mark something. Some vocabularies also
            // add runs of spaces and line breaks this way, which mark nothing.
            let added = attributes & sys::LLAMA_TOKEN_ATTR_USER_DEFINED != 0
                && !bytes.iter().all(u8::is_ascii_whitespace);
            let protocol = attributes & special != 0 || added || end;
            self.longest_token = self.longest_token.max(bytes.len());
            if let (false, [byte]) = (protocol, bytes.as_slice()) {
                if let Some(entry) = single.get_mut(usize::from(*byte)) {
                    *entry = entry.or(Some(token));
                }
            }
            self.kinds.push(Kind { protocol, end });
        }
        // Usable only when every byte a text can start with has its token. Zero is left out:
        // llama.cpp's grammars never allow it.
        let single: Option<Vec<Token>> = single.into_iter().skip(1).collect();
        self.bytes = single.unwrap_or_default();
        // SAFETY: as above.
        self.start = unsafe {
            let bos = sys::llama_vocab_bos(self.vocab);
            (sys::llama_vocab_get_add_bos(self.vocab) && bos >= 0).then_some(bos)
        };
    }

    /// How many tokens the vocabulary has.
    pub(crate) fn token_count(&self) -> usize {
        self.kinds.len()
    }

    fn kind(&self, token: Token) -> Kind {
        usize::try_from(token)
            .ok()
            .and_then(|t| self.kinds.get(t))
            .copied()
            .unwrap_or_default()
    }
}

impl Drop for ModelFile {
    fn drop(&mut self) {
        debug_assert_eq!(
            Arc::strong_count(&self.in_use),
            1,
            "a model is freed while a context still uses it"
        );
        // SAFETY: made by the load, freed once; a context over it is freed before it (the
        // order of the fields in `Llama`).
        unsafe { sys::llama_model_free(self.model) }
    }
}

/// The path for llama.cpp, once the file has been looked at: what is no model file at all is
/// told apart here, with the system's own words.
fn readable(path: &Path) -> Result<CString, LlmError> {
    let bad = |reason: String| LlmError::BadFile { reason };
    let mut magic = [0; 4];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .map_err(|e| bad(e.to_string()))?;
    if &magic != b"GGUF" {
        return Err(bad("not a GGUF file".to_owned()));
    }
    path.to_str()
        .and_then(|p| CString::new(p).ok())
        .ok_or_else(|| bad("the path is not plain text".to_owned()))
}

/// The error for a file llama.cpp would not load.
fn refused(reason: &str) -> LlmError {
    let reason = if reason.is_empty() {
        "llama.cpp gave no reason"
    } else {
        reason
    }
    .to_owned();
    // The file is whole, this llama.cpp does not know what is in it.
    if [
        "unknown model architecture",
        "unknown pre-tokenizer",
        "unknown tokenizer",
    ]
    .iter()
    .any(|k| reason.contains(k))
    {
        LlmError::Unsupported { reason }
    } else {
        LlmError::BadFile { reason }
    }
}

impl Vocabulary for ModelFile {
    fn tokenize(&self, text: &str, control: bool) -> Result<Vec<Token>, LlmError> {
        let failed = |reason: String| LlmError::Failed { reason };
        let length = i32::try_from(text.len()).map_err(|e| failed(e.to_string()))?;
        // No tokeniser makes more tokens than there are bytes, but for a space some add at
        // the start. When one does, llama.cpp says how many and is asked again.
        let mut tokens = vec![0; text.len() + 2];
        for _ in 0..2 {
            let room = i32::try_from(tokens.len()).map_err(|e| failed(e.to_string()))?;
            let mut message = Message::new();
            let (error, size) = message.parts();
            // SAFETY: `text` has `length` bytes and `tokens` room for `room` tokens; `error`
            // has room for `size` bytes.
            let n = unsafe {
                shim::jarvis_llm_tokenize(
                    self.vocab,
                    text.as_ptr().cast::<c_char>(),
                    length,
                    tokens.as_mut_ptr(),
                    room,
                    control,
                    error,
                    size,
                )
            };
            if let Some(reason) = message.thrown() {
                return Err(failed(reason));
            }
            if let Ok(n) = usize::try_from(n) {
                tokens.truncate(n);
                return Ok(tokens);
            }
            tokens.resize(n.unsigned_abs() as usize, 0);
        }
        Err(failed("the text could not be split into tokens".to_owned()))
    }

    fn bytes(&self, token: Token) -> Vec<u8> {
        let mut bytes = vec![0u8; 32];
        for _ in 0..2 {
            let room = i32::try_from(bytes.len()).unwrap_or(i32::MAX);
            // SAFETY: writes at most `room` bytes. `token` came from this vocabulary (its
            // tokeniser, its scores, or a count up to its size); others are asserted against.
            let n = unsafe {
                sys::llama_token_to_piece(
                    self.vocab,
                    token,
                    bytes.as_mut_ptr().cast::<c_char>(),
                    room,
                    0,
                    true,
                )
            };
            if let Ok(n) = usize::try_from(n) {
                bytes.truncate(n);
                return bytes;
            }
            bytes.resize(n.unsigned_abs() as usize, 0);
        }
        Vec::new()
    }

    fn is_protocol(&self, token: Token) -> bool {
        self.kind(token).protocol
    }

    fn is_end(&self, token: Token) -> bool {
        self.kind(token).end
    }

    fn start(&self) -> Option<Token> {
        self.start
    }

    fn longest_token(&self) -> usize {
        self.longest_token
    }
}
