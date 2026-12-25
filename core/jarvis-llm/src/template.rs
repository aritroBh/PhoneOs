//! Prompt templates: what a model expects around the system and user texts.
//!
//! A template is four pieces of fixed text. Only these pieces are tokenised with control
//! tokens recognised; the texts between them never are (`prompt.rs`). The first piece, the
//! system text and the second piece are the same at every step, so they are what is evaluated
//! once and reused.

use crate::backend::Vocabulary;
use crate::types::LlmError;
pub(crate) use crate::types::Template;

/// The fixed text around the system and user texts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Frame {
    /// Before the system text.
    pub open: &'static str,
    /// Between the system text and the user text.
    pub middle: &'static str,
    /// After the user text, up to where the model's reply starts.
    pub close: &'static str,
    /// Between a reply and the next user text.
    pub next: &'static str,
    /// The control tokens among these pieces. A model whose vocabulary lacks one was not
    /// trained on this template.
    pub markers: &'static [&'static str],
}

/// The pieces of `template`; `None` for [`Template::FromFile`], which has to be recognised
/// first.
pub(crate) fn frame(template: Template) -> Option<Frame> {
    Some(match template {
        Template::FromFile => return None,
        Template::ChatMl => Frame {
            open: "<|im_start|>system\n",
            middle: "<|im_end|>\n<|im_start|>user\n",
            close: "<|im_end|>\n<|im_start|>assistant\n",
            next: "<|im_end|>\n<|im_start|>user\n",
            markers: &["<|im_start|>", "<|im_end|>"],
        },
        // The empty thinking block is what these models' own template writes when thinking is
        // switched off: the reply goes on after it.
        Template::ChatMlNoThink => Frame {
            open: "<|im_start|>system\n",
            middle: "<|im_end|>\n<|im_start|>user\n",
            close: "<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n",
            next: "<|im_end|>\n<|im_start|>user\n",
            markers: &["<|im_start|>", "<|im_end|>", "<think>", "</think>"],
        },
        Template::Gemma => Frame {
            open: "<start_of_turn>user\n",
            middle: "\n\n",
            close: "<end_of_turn>\n<start_of_turn>model\n",
            next: "<end_of_turn>\n<start_of_turn>user\n",
            markers: &["<start_of_turn>", "<end_of_turn>"],
        },
        Template::Llama3 => Frame {
            open: "<|start_header_id|>system<|end_header_id|>\n\n",
            middle: "<|eot_id|><|start_header_id|>user<|end_header_id|>\n\n",
            close: "<|eot_id|><|start_header_id|>assistant<|end_header_id|>\n\n",
            next: "<|eot_id|><|start_header_id|>user<|end_header_id|>\n\n",
            markers: &["<|start_header_id|>", "<|end_header_id|>", "<|eot_id|>"],
        },
        // Thinking is on only when the system turn starts with `<|think|>`.
        Template::Gemma4 => Frame {
            open: "<|turn>system\n",
            middle: "<turn|>\n<|turn>user\n",
            close: "<turn|>\n<|turn>model\n",
            next: "<turn|>\n<|turn>user\n",
            markers: &["<|turn>", "<turn|>"],
        },
    })
}

/// Which template a model file's own chat template (a Jinja program) is. The program is not
/// run: it is recognised by the markers it writes, so only the templates above can come out.
pub(crate) fn recognise(chat_template: &str) -> Option<Template> {
    let writes = |marker: &str| chat_template.contains(marker);
    if writes("<|im_start|>") && writes("<|im_end|>") {
        // A switch for thinking means the model thinks unless told not to. A template that
        // only strips old thinking blocks from the history has no switch.
        if writes("enable_thinking") && writes("<think>") {
            Some(Template::ChatMlNoThink)
        } else {
            Some(Template::ChatMl)
        }
    } else if writes("<|turn>") && writes("<turn|>") {
        Some(Template::Gemma4)
    } else if writes("<start_of_turn>") && writes("<end_of_turn>") {
        Some(Template::Gemma)
    } else if writes("<|start_header_id|>") && writes("<|eot_id|>") {
        Some(Template::Llama3)
    } else {
        None
    }
}

/// Refuses a template whose markers are not control tokens of the model: it would read them as
/// text, and nothing would mark where the owner's words end and the screen begins.
pub(crate) fn check(frame: &Frame, vocabulary: &impl Vocabulary) -> Result<(), LlmError> {
    for marker in frame.markers {
        let tokens = vocabulary.tokenize(marker, true)?;
        if !matches!(tokens.as_slice(), [t] if vocabulary.is_protocol(*t)) {
            return Err(LlmError::Unsupported {
                reason: format!("the template: this model has no control token {marker}"),
            });
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) const ALL: [Template; 5] = [
    Template::ChatMl,
    Template::ChatMlNoThink,
    Template::Gemma,
    Template::Llama3,
    Template::Gemma4,
];

#[cfg(test)]
mod tests {
    use super::*;

    fn rendered(template: Template) -> String {
        let f = frame(template).unwrap();
        format!("{}SYSTEM{}USER{}", f.open, f.middle, f.close)
    }

    /// The expected strings were written by the models' own chat templates (run with Jinja
    /// over a system and a user message, with a reply to follow and thinking off); the
    /// beginning-of-text token those templates also write is added by token id instead.
    #[test]
    fn each_template_writes_what_the_models_own_template_writes() {
        assert_eq!(
            rendered(Template::ChatMl),
            "<|im_start|>system\nSYSTEM<|im_end|>\n<|im_start|>user\nUSER<|im_end|>\n<|im_start|>assistant\n"
        );
        assert_eq!(
            rendered(Template::ChatMlNoThink),
            "<|im_start|>system\nSYSTEM<|im_end|>\n<|im_start|>user\nUSER<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n"
        );
        assert_eq!(
            rendered(Template::Gemma),
            "<start_of_turn>user\nSYSTEM\n\nUSER<end_of_turn>\n<start_of_turn>model\n"
        );
        assert_eq!(
            rendered(Template::Llama3),
            "<|start_header_id|>system<|end_header_id|>\n\nSYSTEM<|eot_id|><|start_header_id|>user<|end_header_id|>\n\nUSER<|eot_id|><|start_header_id|>assistant<|end_header_id|>\n\n"
        );
        assert_eq!(
            rendered(Template::Gemma4),
            "<|turn>system\nSYSTEM<turn|>\n<|turn>user\nUSER<turn|>\n<|turn>model\n"
        );
        assert_eq!(frame(Template::FromFile), None);
    }

    /// Between a reply and the next user text, too, as their own templates write it. (What
    /// Qwen3.5's own then leaves out, the empty thinking block before an earlier reply, stays:
    /// it is in the model's memory where the reply was generated.)
    #[test]
    fn a_reply_ends_and_the_next_text_begins_as_the_models_own_template_has_it() {
        for (template, between) in [
            (Template::ChatMl, "<|im_end|>\n<|im_start|>user\n"),
            (Template::ChatMlNoThink, "<|im_end|>\n<|im_start|>user\n"),
            (Template::Gemma, "<end_of_turn>\n<start_of_turn>user\n"),
            (
                Template::Llama3,
                "<|eot_id|><|start_header_id|>user<|end_header_id|>\n\n",
            ),
            (Template::Gemma4, "<turn|>\n<|turn>user\n"),
        ] {
            assert_eq!(frame(template).unwrap().next, between, "{template:?}");
        }
    }

    #[test]
    fn every_marker_is_in_its_template_and_no_control_text_is_left_unnamed() {
        for t in ALL {
            let f = frame(t).unwrap();
            let mut rest = format!("{}{}{}{}", f.open, f.middle, f.close, f.next);
            for m in f.markers {
                assert!(rest.contains(m), "{t:?} does not write {m}");
                rest = rest.replace(m, "");
            }
            assert!(!rest.contains(['<', '>', '|']), "{t:?}: {rest:?}");
        }
    }

    #[test]
    fn a_template_the_model_does_not_know_is_refused() {
        let v = crate::fake::FakeVocabulary;
        for t in ALL {
            assert_eq!(check(&frame(t).unwrap(), &v), Ok(()), "{t:?}");
        }
        let unknown = Frame {
            markers: &["<|im_start|>", "[INST]"],
            ..frame(Template::ChatMl).unwrap()
        };
        let Err(LlmError::Unsupported { reason }) = check(&unknown, &v) else {
            panic!("not refused");
        };
        assert!(reason.contains("[INST]"), "{reason}");
    }

    #[test]
    fn a_files_own_template_is_recognised_by_what_it_writes() {
        // Cut down from the files of the models named.
        let qwen3_instruct = "{{- '<|im_start|>system\\n' + messages[0].content + '<|im_end|>\\n' }}{%- if '</think>' in content %}{{- '<|im_start|>' + message.role + '\\n<think>\\n' }}";
        let qwen35 = "{{- '<|im_start|>assistant\\n' }}{%- if enable_thinking is defined and enable_thinking is true %}{{- '<think>\\n' }}{%- else %}{{- '<think>\\n\\n</think>\\n\\n' }}{{- '<|im_end|>\\n' }}";
        let gemma3 = "{{ '<start_of_turn>' + role + '\\n' }}{{ '<end_of_turn>\\n' }}";
        let gemma4 = "{%- set enable_thinking = enable_thinking | default(false) -%}{{- '<|turn>system\\n' -}}{{- '<turn|>\\n' -}}{{- '<|channel>thought\\n' -}}";
        let llama3 = "{{- '<|start_header_id|>' + message['role'] + '<|end_header_id|>\\n\\n' + message['content'] | trim + '<|eot_id|>' }}";
        assert_eq!(recognise(qwen3_instruct), Some(Template::ChatMl));
        assert_eq!(recognise(qwen35), Some(Template::ChatMlNoThink));
        assert_eq!(recognise(gemma3), Some(Template::Gemma));
        assert_eq!(recognise(gemma4), Some(Template::Gemma4));
        assert_eq!(recognise(llama3), Some(Template::Llama3));
        assert_eq!(recognise("[INST] {{ prompt }} [/INST]"), None);
        assert_eq!(recognise(""), None);
        // A template that writes only one marker of a kind is another one.
        for half in [
            "<|im_start|>",
            "<|im_end|>",
            "<|turn>",
            "<turn|>",
            "<start_of_turn>",
            "<end_of_turn>",
            "<|start_header_id|>",
            "<|eot_id|>",
        ] {
            assert_eq!(recognise(half), None, "{half}");
        }
    }
}
