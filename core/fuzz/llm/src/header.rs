//! A model file's header as values, so that one of them can be changed and the rest stays
//! readable: raw damage rarely gets past the first length it hits.

/// GGUF's numbers for the kinds of values.
const TEXT: u32 = 8;
const LIST: u32 = 9;
/// Bytes of one value of each kind (0: it says its own length).
const SIZES: [usize; 13] = [1, 1, 2, 2, 4, 4, 4, 1, 0, 0, 8, 8, 8];

/// Longest list an edit makes: reading a file with more takes seconds, not a bug.
const LONGEST: usize = 4_096;

#[derive(Clone)]
enum Value {
    Number(u32, Vec<u8>),
    Text(Vec<u8>),
    /// The kind it claims, the length it claims when that is a lie, and what is in it.
    List(u32, Option<u64>, Vec<Value>),
}

#[derive(Clone)]
struct Tensor {
    name: Vec<u8>,
    sizes: Vec<u64>,
    kind: u32,
    offset: u64,
}

/// A header, taken apart.
#[derive(Clone)]
pub struct Header {
    values: Vec<(Vec<u8>, Value)>,
    tensors: Vec<Tensor>,
}

/// Names of values llama.cpp asks for; `*` stands for the architecture.
const KEYS: &[&str] = &[
    "general.alignment",
    "general.file_type",
    "general.quantization_version",
    "split.count",
    "split.no",
    "split.tensors.count",
    "tokenizer.chat_template",
    "tokenizer.ggml.add_bos_token",
    "tokenizer.ggml.add_eos_token",
    "tokenizer.ggml.add_space_prefix",
    "tokenizer.ggml.eom_token_id",
    "tokenizer.ggml.eot_token_id",
    "tokenizer.ggml.fim_pre_token_id",
    "tokenizer.ggml.mask_token_id",
    "tokenizer.ggml.merges",
    "tokenizer.ggml.pre",
    "tokenizer.ggml.precompiled_charsmap",
    "tokenizer.ggml.remove_extra_whitespaces",
    "tokenizer.ggml.suppress_tokens",
    "tokenizer.ggml.token_type_count",
    "*.vocab_size",
    "*.attention.causal",
    "*.attention.clamp_kqv",
    "*.attention.group_norm_groups",
    "*.attention.key_length",
    "*.attention.layer_norm_epsilon",
    "*.attention.recurrent_layers",
    "*.attention.shared_kv_layers",
    "*.attention.sliding_window",
    "*.attention.sliding_window_pattern",
    "*.attention.value_length",
    "*.decoder_block_count",
    "*.embedding_length_per_layer_input",
    "*.expert_count",
    "*.expert_feed_forward_length",
    "*.expert_group_count",
    "*.expert_used_count",
    "*.final_logit_softcapping",
    "*.full_attention_interval",
    "*.leading_dense_block_count",
    "*.logit_scale",
    "*.nextn_predict_layers",
    "*.pooling_type",
    "*.rope.dimension_sections",
    "*.rope.freq_base",
    "*.rope.scaling.attn_factor",
    "*.rope.scaling.factor",
    "*.rope.scaling.original_context_length",
    "*.rope.scaling.type",
    "*.ssm.conv_kernel",
    "*.ssm.inner_size",
    "*.ssm.state_size",
    "*.wkv.head_size",
];

/// Texts that choose something: architectures, tokenisers, scalings, templates, token names.
const WORDS: &[&str] = &[
    "llama",
    "qwen3",
    "qwen35",
    "gemma3",
    "gemma4",
    "mamba",
    "bert",
    "rwkv7",
    "t5",
    "deepseek2",
    "phi3",
    "gpt2",
    "rwkv",
    "plamo2",
    "none",
    "no_vocab",
    "default",
    "llama-bpe",
    "yarn",
    "linear",
    "longrope",
    "{% for m in messages %}<|im_start|>{{ m.role }}{% endfor %}",
    "<|im_start|>",
    "<|im_end|>",
    "<|endoftext|>",
    "<end_of_turn>",
    "<0x0A>",
    "<0x41>",
    "\u{2581}",
    "\u{2581}a b",
    "a",
    "",
    "blk.0.attn_q.weight",
    "blk.99.attn_q.weight",
    "rope_freqs.weight",
    "output.weight",
];

/// Reads a well-formed header.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> &'a [u8] {
        let (a, rest) = self.0.split_at(n);
        self.0 = rest;
        a
    }

    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.take(4).try_into().expect("four"))
    }

    fn u64(&mut self) -> u64 {
        u64::from_le_bytes(self.take(8).try_into().expect("eight"))
    }

    fn text(&mut self) -> Vec<u8> {
        let n = self.u64() as usize;
        self.take(n).to_vec()
    }

    fn value(&mut self, kind: u32) -> Value {
        match kind {
            TEXT => Value::Text(self.text()),
            LIST => {
                let kind = self.u32();
                let n = self.u64();
                Value::List(kind, None, (0..n).map(|_| self.value(kind)).collect())
            }
            _ => Value::Number(kind, self.take(SIZES[kind as usize]).to_vec()),
        }
    }
}

fn put_text(out: &mut Vec<u8>, text: &[u8]) {
    out.extend((text.len() as u64).to_le_bytes());
    out.extend(text);
}

impl Value {
    fn kind(&self) -> u32 {
        match self {
            Value::Number(kind, _) => *kind,
            Value::Text(_) => TEXT,
            Value::List(..) => LIST,
        }
    }

    fn write(&self, out: &mut Vec<u8>) {
        match self {
            Value::Number(_, bytes) => out.extend(bytes),
            Value::Text(t) => put_text(out, t),
            Value::List(kind, claimed, items) => {
                out.extend(kind.to_le_bytes());
                out.extend(claimed.unwrap_or(items.len() as u64).to_le_bytes());
                items.iter().for_each(|i| i.write(out));
            }
        }
    }
}

/// The fuzzer's bytes as choices; zeros when they are used up.
pub struct Choices<'a>(pub &'a [u8]);

impl Choices<'_> {
    fn byte(&mut self) -> u8 {
        let (first, rest) = self.0.split_first().map_or((0, self.0), |(f, r)| (*f, r));
        self.0 = rest;
        first
    }

    fn below(&mut self, n: usize) -> usize {
        let v = usize::from(self.byte()) << 8 | usize::from(self.byte());
        v % n.max(1)
    }

    /// A number that is at the edge of something, or any other.
    fn number(&mut self) -> u64 {
        match self.below(14) {
            0 => 0,
            1 => 1,
            2 => 2,
            3 => u64::MAX,
            4 => i64::MAX as u64,
            5 => 1 << 63,
            6 => u64::from(u32::MAX),
            7 => i32::MAX as u64,
            8 => 1 << 31,
            9 => 511,
            10 => 513,
            11 => u64::from(f32::NAN.to_bits()),
            12 => u64::from(self.byte()),
            _ => u64::from_le_bytes(std::array::from_fn(|_| self.byte())),
        }
    }

    fn text(&mut self) -> Vec<u8> {
        if self.below(4) == 0 {
            let n = self.below(12);
            (0..n).map(|_| self.byte()).collect()
        } else {
            WORDS[self.below(WORDS.len())].into()
        }
    }

    fn value(&mut self) -> Value {
        match self.below(6) {
            0 => Value::Text(self.text()),
            1 => {
                let n = self.below(9);
                Value::List(
                    TEXT,
                    None,
                    (0..n).map(|_| Value::Text(self.text())).collect(),
                )
            }
            2 => {
                let (n, first) = (self.below(9), self.number());
                let number =
                    |i: usize| (first.wrapping_add(i as u64) as u32).to_le_bytes().to_vec();
                Value::List(
                    4,
                    None,
                    (0..n).map(|i| Value::Number(4, number(i))).collect(),
                )
            }
            _ => {
                let kind = [0, 4, 4, 5, 6, 7, 10][self.below(7)];
                let bytes = self.number().to_le_bytes()[..SIZES[kind as usize]].to_vec();
                Value::Number(kind, bytes)
            }
        }
    }
}

impl Header {
    /// Takes a well-formed header apart.
    pub fn read(bytes: &[u8]) -> Header {
        let mut r = Reader(&bytes[8..]);
        let (tensors, values) = (r.u64(), r.u64());
        let values = (0..values)
            .map(|_| {
                let key = r.text();
                let kind = r.u32();
                (key, r.value(kind))
            })
            .collect();
        let tensors = (0..tensors)
            .map(|_| Tensor {
                name: r.text(),
                sizes: (0..r.u32()).map(|_| r.u64()).collect(),
                kind: r.u32(),
                offset: r.u64(),
            })
            .collect();
        Header { values, tensors }
    }

    /// The bytes of the file up to its weights.
    pub fn write(&self) -> Vec<u8> {
        let mut out = b"GGUF\x03\0\0\0".to_vec();
        out.extend((self.tensors.len() as u64).to_le_bytes());
        out.extend((self.values.len() as u64).to_le_bytes());
        for (key, value) in &self.values {
            put_text(&mut out, key);
            out.extend(value.kind().to_le_bytes());
            value.write(&mut out);
        }
        for t in &self.tensors {
            put_text(&mut out, &t.name);
            out.extend((t.sizes.len() as u32).to_le_bytes());
            t.sizes.iter().for_each(|s| out.extend(s.to_le_bytes()));
            out.extend(t.kind.to_le_bytes());
            out.extend(t.offset.to_le_bytes());
        }
        out
    }

    fn architecture(&self) -> Vec<u8> {
        self.values
            .iter()
            .find_map(|(k, v)| match v {
                Value::Text(t) if k == b"general.architecture" => Some(t.clone()),
                _ => None,
            })
            .unwrap_or_default()
    }

    /// One change.
    pub fn edit(&mut self, c: &mut Choices<'_>) {
        let (at, t) = (c.below(self.values.len()), c.below(self.tensors.len()));
        match c.below(16) {
            // Another value under a name the file has.
            0..=3 => {
                if let Some((_, v)) = self.values.get_mut(at) {
                    match v {
                        Value::Number(kind, bytes) => {
                            *bytes = c.number().to_le_bytes()[..SIZES[*kind as usize]].to_vec();
                        }
                        Value::Text(t) => *t = c.text(),
                        Value::List(..) => change_list(v, c),
                    }
                }
            }
            4..=6 => {
                let lists: Vec<usize> = (0..self.values.len())
                    .filter(|i| matches!(self.values[*i].1, Value::List(..)))
                    .collect();
                if let Some(i) = lists.get(c.below(lists.len())) {
                    change_list(&mut self.values[*i].1, c);
                }
            }
            // A value of another kind, a new one, one less, two with one name.
            7 => {
                if let Some((_, v)) = self.values.get_mut(at) {
                    *v = c.value();
                }
            }
            8 | 9 => {
                let mut name = KEYS[c.below(KEYS.len())].as_bytes().to_vec();
                if let Some(rest) = name.strip_prefix(b"*") {
                    name = [self.architecture().as_slice(), rest].concat();
                }
                self.values.push((name, c.value()));
            }
            10 if at < self.values.len() => {
                self.values.remove(at);
            }
            // Another architecture, with the values of the old one under its name.
            11 => {
                let (old, new) = (self.architecture(), WORDS[c.below(11)].as_bytes());
                for (key, value) in &mut self.values {
                    if key == b"general.architecture" {
                        *value = Value::Text(new.to_vec());
                    } else if let Some(rest) = key.strip_prefix(old.as_slice()) {
                        *key = [new, rest].concat();
                    }
                }
            }
            12 if t < self.tensors.len() => {
                self.tensors.remove(t);
            }
            13 => {
                if let Some(tensor) = self.tensors.get_mut(t) {
                    tensor.name = c.text();
                }
            }
            14 => {
                if let Some(tensor) = self.tensors.get_mut(t) {
                    match c.below(4) {
                        0 => tensor.sizes.push(c.number()),
                        1 => {
                            tensor.sizes.pop();
                        }
                        _ => {
                            let i = c.below(tensor.sizes.len());
                            if let Some(s) = tensor.sizes.get_mut(i) {
                                *s = c.number();
                            }
                        }
                    }
                }
            }
            _ => {
                if let Some(tensor) = self.tensors.get_mut(t) {
                    // The weights of a norm keep their type: another one is known to end the
                    // process with the first prompt (`LocalModel::open` says so).
                    if c.below(2) == 0 && tensor.sizes.len() > 1 {
                        tensor.kind = c.number() as u32 % 50;
                    } else {
                        tensor.offset = c.number();
                    }
                }
            }
        }
    }
}

fn change_list(v: &mut Value, c: &mut Choices<'_>) {
    let Value::List(kind, claimed, items) = v else {
        return;
    };
    let at = c.below(items.len());
    match c.below(8) {
        0 => items.truncate(at),
        1 => {
            let more: Vec<Value> = items.iter().take(1 + c.below(600)).cloned().collect();
            items.extend(more);
            items.truncate(LONGEST);
        }
        2 => *claimed = Some(c.number()),
        3 => *kind = c.byte().into(),
        4 => {
            // One is the same as another.
            if let Some(other) = items.get(c.below(items.len())).cloned() {
                items[at] = other;
            }
        }
        _ => match items.get_mut(at) {
            Some(Value::Text(t)) => *t = c.text(),
            Some(Value::Number(kind, bytes)) => {
                *bytes = c.number().to_le_bytes()[..SIZES[*kind as usize]].to_vec();
            }
            _ => {}
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_header_is_written_as_it_was_read() {
        let header = crate::small_model().header;
        assert!(Header::read(&header).write() == header);
    }
}
