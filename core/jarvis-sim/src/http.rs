//! An OpenAI-compatible chat-completions client (feature `http`).
//!
//! Plain `http://` to a local server (Ollama, LM Studio, llama.cpp server) is the intended
//! use; the build has no TLS. Requests are deterministic: temperature 0, no streaming.
//!
//! Structured output: a request that carries the action schema asks for
//! `response_format: {type: "json_schema", ...}`. Not every server takes that (some accept
//! only `json_object`, which some of them constrain with a `schema` field, and some none at
//! all), so when the server answers 4xx/5xx and its error names the response format, the
//! request is sent again once with `json_object` (schema attached), then once without a
//! response format. The mode that worked is kept for later requests and reported by
//! [`Model::response_format`] and in the transcript note.
//!
//! [`HttpModel::with_gbnf`] sends the core's own GBNF grammar instead, as llama.cpp's server
//! takes it (the top-level `grammar` field the shell sends too). There is no falling back
//! from it: a server that does not know the field ignores it silently, so
//! [`HttpModel::check_grammar`] asks for something only a constrained reply can be, once,
//! before a run counts as constrained.

use std::time::{Duration, Instant};

use jarvis_proto::{ModelOutput, ModelRequest, RequestKind};
use serde_json::{json, Value};

use crate::model::{Model, ModelError, ModelUsage};

/// Default per-request timeout.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(120);
/// Longest slice of an error body kept in messages.
const MAX_ERROR_BODY: usize = 300;

/// How a request asks for structured output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResponseFormat {
    /// `"grammar": "<GBNF>"` (llama.cpp's server): the core's own grammar.
    Gbnf,
    /// `{"type": "json_schema", "json_schema": {...}}` (OpenAI style).
    JsonSchema,
    /// `{"type": "json_object", "schema": {...}}` (JSON mode; some servers honour the schema).
    JsonObject,
    /// No `response_format`; the prompt alone asks for JSON.
    Unconstrained,
}

impl ResponseFormat {
    /// The name used in reports.
    pub fn name(self) -> &'static str {
        match self {
            ResponseFormat::Gbnf => "gbnf",
            ResponseFormat::JsonSchema => "json_schema",
            ResponseFormat::JsonObject => "json_object",
            ResponseFormat::Unconstrained => "none",
        }
    }

    fn fallback(self) -> Option<ResponseFormat> {
        match self {
            ResponseFormat::JsonSchema => Some(ResponseFormat::JsonObject),
            ResponseFormat::JsonObject => Some(ResponseFormat::Unconstrained),
            ResponseFormat::Unconstrained | ResponseFormat::Gbnf => None,
        }
    }
}

/// Whether an error body blames the response format.
fn rejects_response_format(body: &str) -> bool {
    let b = body.to_lowercase();
    ["response_format", "json_schema", "json_object"]
        .iter()
        .any(|k| b.contains(k))
}

/// Speaks `POST {base}/chat/completions`.
#[derive(Debug)]
pub struct HttpModel {
    base_url: String,
    model: String,
    api_key: Option<String>,
    agent: ureq::Agent,
    note: Option<String>,
    real_ms: Option<u64>,
    format: ResponseFormat,
    schema_requested: bool,
    temperature: f64,
    seed: Option<u64>,
    usage: Option<ModelUsage>,
}

/// The grammar [`HttpModel::check_grammar`] asks with, and the only replies it allows.
const CHECK_GRAMMAR: &str = "root ::= \"<\" [0-9] [0-9] \">\"";

impl HttpModel {
    /// A client for `base_url` (for example `http://localhost:11434/v1`) and a model name.
    pub fn new(base_url: &str, model: &str) -> Self {
        Self {
            base_url: base_url.trim_end_matches('/').to_owned(),
            model: model.to_owned(),
            api_key: None,
            agent: ureq::AgentBuilder::new().timeout(DEFAULT_TIMEOUT).build(),
            note: None,
            real_ms: None,
            format: ResponseFormat::JsonSchema,
            schema_requested: false,
            temperature: 0.0,
            seed: None,
            usage: None,
        }
    }

    /// Sends the request's GBNF grammar instead of its JSON schema.
    pub fn with_gbnf(mut self) -> Self {
        self.format = ResponseFormat::Gbnf;
        self
    }

    /// Samples at `temperature` with `seed` (0 and the server's default otherwise). At
    /// temperature 0 a run repeats itself; the spread between runs needs both.
    pub fn with_sampling(mut self, temperature: f64, seed: Option<u64>) -> Self {
        self.temperature = temperature;
        self.seed = seed;
        self
    }

    /// Checks that the server enforces grammars: a request for a greeting whose grammar only
    /// allows two digits in angle brackets.
    pub fn check_grammar(&mut self) -> Result<(), ModelError> {
        let kept = std::mem::replace(&mut self.format, ResponseFormat::Gbnf);
        let reply = self.generate(&ModelRequest {
            system: "You greet people.".to_owned(),
            user: "Say hello.".to_owned(),
            max_tokens: 16,
            grammar: Some(CHECK_GRAMMAR.to_owned()),
            ..ModelRequest::default()
        });
        self.format = kept;
        let text = reply?.text;
        let inner = text
            .trim()
            .strip_prefix('<')
            .and_then(|t| t.strip_suffix('>'));
        match inner {
            Some(d) if d.len() == 2 && d.chars().all(|c| c.is_ascii_digit()) => Ok(()),
            _ => Err(ModelError::Http(format!(
                "the server does not enforce grammars: asked for two digits in angle brackets, got {text:?}"
            ))),
        }
    }

    /// The structured-output mode requests currently use.
    pub fn format(&self) -> ResponseFormat {
        self.format
    }

    /// Sets the whole-request timeout.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.agent = ureq::AgentBuilder::new().timeout(timeout).build();
        self
    }

    /// Sends `Authorization: Bearer <key>`.
    pub fn with_api_key(mut self, key: &str) -> Self {
        self.api_key = Some(key.to_owned());
        self
    }

    /// The JSON body for a request, with the current [`ResponseFormat`].
    ///
    /// Text, not a JSON map: the schema goes in exactly as the core wrote it. A map would
    /// sort its keys, and llama.cpp makes the model write its reply in the order in which
    /// the schema's keys stand.
    pub fn request_body(&self, req: &ModelRequest) -> String {
        self.body_with(req, self.format)
    }

    fn body_with(&self, req: &ModelRequest, format: ResponseFormat) -> String {
        let mut messages = vec![json!({"role": "system", "content": req.system})];
        for turn in &req.turns {
            messages.push(json!({"role": "user", "content": turn.user}));
            messages.push(json!({"role": "assistant", "content": turn.reply}));
        }
        messages.push(json!({"role": "user", "content": req.user}));
        let mut body = json!({
            "model": self.model,
            "messages": messages,
            "max_tokens": req.max_tokens,
            "temperature": 0,
            "stream": false,
        });
        if let Value::Object(m) = &mut body {
            if self.temperature > 0.0 {
                m.insert("temperature".to_owned(), json!(self.temperature));
            }
            if let Some(seed) = self.seed {
                m.insert("seed".to_owned(), json!(seed));
            }
            if let (ResponseFormat::Gbnf, Some(g)) = (format, &req.grammar) {
                m.insert("grammar".to_owned(), json!(g));
            }
        }
        let mut body = body.to_string();
        let schema = req
            .json_schema
            .as_deref()
            .filter(|s| serde_json::from_str::<serde::de::IgnoredAny>(s).is_ok());
        let response_format = schema.and_then(|schema| match format {
            ResponseFormat::JsonSchema => Some(format!(
                r#"{{"type":"json_schema","json_schema":{{"name":"jarvis_action","strict":true,"schema":{schema}}}}}"#
            )),
            ResponseFormat::JsonObject => {
                Some(format!(r#"{{"type":"json_object","schema":{schema}}}"#))
            }
            ResponseFormat::Unconstrained | ResponseFormat::Gbnf => None,
        });
        if let Some(rf) = response_format {
            // Behind the object's opening brace; the fields above follow.
            body.insert_str(1, &format!(r#""response_format":{rf},"#));
        }
        body
    }

    /// Tokens and time of a response: `usage`, and llama.cpp's `timings` where it sends them.
    pub fn parse_usage(body: &str) -> Option<ModelUsage> {
        let v: Value = serde_json::from_str(body).ok()?;
        let tokens = |p: &str| v.pointer(p).and_then(Value::as_u64);
        // Milliseconds are fractions there.
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let ms = |p: &str| {
            v.pointer(p)
                .and_then(Value::as_f64)
                .map_or(0, |x| x.max(0.0).round() as u64)
        };
        let prompt_tokens = tokens("/usage/prompt_tokens")?;
        Some(ModelUsage {
            calls: 1,
            prompt_tokens,
            evaluated_tokens: tokens("/timings/prompt_n").unwrap_or(prompt_tokens),
            reply_tokens: tokens("/usage/completion_tokens").unwrap_or(0),
            prompt_ms: ms("/timings/prompt_ms"),
            reply_ms: ms("/timings/predicted_ms"),
        })
    }

    /// The text of the first choice in a chat-completions response.
    pub fn parse_response(body: &str) -> Result<String, ModelError> {
        let v: Value = serde_json::from_str(body)
            .map_err(|e| ModelError::Http(format!("response is not JSON: {e}")))?;
        v.pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| {
                let shown: String = body.chars().take(MAX_ERROR_BODY).collect();
                ModelError::Http(format!(
                    "response has no choices[0].message.content: {shown}"
                ))
            })
    }
}

impl Model for HttpModel {
    fn generate(&mut self, req: &ModelRequest) -> Result<ModelOutput, ModelError> {
        let mut notes: Vec<String> = Vec::new();
        if req.kind == RequestKind::Vision || req.image.is_some() {
            notes.push(
                "vision request sent as text only (the simulator has no screenshots)".to_owned(),
            );
        }
        let with_schema = req.json_schema.is_some() || req.grammar.is_some();
        self.schema_requested |= with_schema;
        let url = format!("{}/chat/completions", self.base_url);
        let started = Instant::now();
        let result = loop {
            let mut call = self
                .agent
                .post(&url)
                .set("Content-Type", "application/json");
            if let Some(k) = &self.api_key {
                call = call.set("Authorization", &format!("Bearer {k}"));
            }
            match call.send_string(&self.body_with(req, self.format)) {
                Ok(resp) => {
                    break resp.into_string().map_err(|e| {
                        ModelError::Http(format!("reading the response failed: {e}"))
                    });
                }
                Err(ureq::Error::Status(code, resp)) => {
                    let body = resp.into_string().unwrap_or_default();
                    let next = self
                        .format
                        .fallback()
                        .filter(|_| with_schema && code >= 400 && rejects_response_format(&body));
                    if let Some(next) = next {
                        notes.push(format!(
                            "the server rejected response_format {} (HTTP {code}); using {} from now on",
                            self.format.name(),
                            next.name()
                        ));
                        self.format = next;
                        continue;
                    }
                    let shown: String = body.chars().take(MAX_ERROR_BODY).collect();
                    break Err(ModelError::Http(format!("HTTP {code} from {url}: {shown}")));
                }
                Err(e) => break Err(ModelError::Http(format!("request to {url} failed: {e}"))),
            }
        };
        self.real_ms = Some(u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX));
        self.note = (!notes.is_empty()).then(|| notes.join("; "));
        let body = result?;
        self.usage = Self::parse_usage(&body);
        Ok(ModelOutput {
            text: Self::parse_response(&body)?,
        })
    }

    fn take_usage(&mut self) -> Option<ModelUsage> {
        self.usage.take()
    }

    fn name(&self) -> String {
        format!("http {} @ {}", self.model, self.base_url)
    }

    fn take_note(&mut self) -> Option<String> {
        self.note.take()
    }

    fn take_real_ms(&mut self) -> Option<u64> {
        self.real_ms.take()
    }

    fn response_format(&self) -> Option<String> {
        self.schema_requested.then(|| self.format.name().to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    /// The body of `req`, read back.
    fn body(m: &HttpModel, req: &ModelRequest) -> Value {
        serde_json::from_str(&m.request_body(req)).unwrap()
    }

    #[test]
    fn body_has_system_and_user_messages_and_schema_when_present() {
        let m = HttpModel::new("http://localhost:11434/v1/", "qwen");
        let req = ModelRequest {
            system: "S".into(),
            user: "U".into(),
            max_tokens: 160,
            json_schema: Some("{\"type\":\"object\"}".into()),
            ..ModelRequest::default()
        };
        let b = body(&m, &req);
        assert_eq!(b["messages"][0]["role"], "system");
        assert_eq!(b["messages"][1]["content"], "U");
        assert_eq!(b["temperature"], 0);
        assert_eq!(b["max_tokens"], 160);
        assert_eq!(
            b["response_format"]["json_schema"]["schema"]["type"],
            "object"
        );
        let plain = body(&m, &ModelRequest::default());
        assert!(plain.get("response_format").is_none());
    }

    /// llama.cpp makes the model write its reply in the order of the schema's keys, so the
    /// server has to get the core's text and not a copy with sorted keys.
    #[test]
    fn the_schema_is_sent_exactly_as_the_core_wrote_it() {
        let schema = jarvis_agent::action_json_schema();
        let req = ModelRequest {
            json_schema: Some(schema.clone()),
            ..ModelRequest::default()
        };
        let mut m = HttpModel::new("http://localhost:11434/v1", "qwen");
        for format in [ResponseFormat::JsonSchema, ResponseFormat::JsonObject] {
            m.format = format;
            let body = m.request_body(&req);
            assert!(body.contains(&schema), "{}: {body}", format.name());
            assert!(serde_json::from_str::<Value>(&body).is_ok());
        }
    }

    #[test]
    fn parses_content_and_reports_bad_bodies() {
        let ok =
            r#"{"choices":[{"message":{"role":"assistant","content":"{\"action\":\"done\"}"}}]}"#;
        assert_eq!(
            HttpModel::parse_response(ok).unwrap(),
            "{\"action\":\"done\"}"
        );
        assert!(HttpModel::parse_response("{}").is_err());
        assert!(HttpModel::parse_response("nope").is_err());
    }

    /// Serves one canned HTTP response on a local port and returns the request text.
    fn serve_once(status: &str, body: &str) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let reply = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        let h = std::thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            // Read headers plus Content-Length bytes: one `read` can return before the
            // body arrives, and replying then resets the connection under the client.
            let mut buf = Vec::new();
            let mut chunk = [0u8; 8192];
            loop {
                let n = s.read(&mut chunk).unwrap();
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                let text = String::from_utf8_lossy(&buf);
                if let Some(head_end) = text.find("\r\n\r\n") {
                    let content_length = text[..head_end]
                        .lines()
                        .find_map(|l| {
                            let (k, v) = l.split_once(':')?;
                            k.eq_ignore_ascii_case("content-length")
                                .then(|| v.trim().parse::<usize>().ok())?
                        })
                        .unwrap_or(0);
                    if buf.len() >= head_end + 4 + content_length {
                        break;
                    }
                }
            }
            s.write_all(reply.as_bytes()).unwrap();
            String::from_utf8_lossy(&buf).into_owned()
        });
        (url, h)
    }

    #[test]
    fn round_trip_against_a_local_stub_server() {
        let (url, h) = serve_once(
            "200 OK",
            r#"{"choices":[{"message":{"content":"{\"action\":\"done\",\"summary\":\"ok\"}"}}]}"#,
        );
        let mut m = HttpModel::new(&url, "stub");
        let out = m
            .generate(&ModelRequest {
                user: "hello".into(),
                max_tokens: 8,
                ..ModelRequest::default()
            })
            .unwrap();
        assert!(out.text.contains("done"));
        let sent = h.join().unwrap();
        assert!(sent.starts_with("POST /v1/chat/completions"), "{sent}");
        assert!(sent.contains("\"temperature\":0"));
        assert!(m.take_real_ms().is_some());
    }

    /// Serves canned responses, one connection each, and returns the request texts.
    fn serve_seq(
        replies: Vec<(&'static str, String)>,
    ) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        let h = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for (status, body) in replies {
                let (mut s, _) = listener.accept().unwrap();
                let mut buf = Vec::new();
                let mut chunk = [0u8; 8192];
                loop {
                    let n = s.read(&mut chunk).unwrap();
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    let text = String::from_utf8_lossy(&buf);
                    if let Some(head_end) = text.find("\r\n\r\n") {
                        let len = text[..head_end]
                            .lines()
                            .find_map(|l| {
                                let (k, v) = l.split_once(':')?;
                                k.eq_ignore_ascii_case("content-length")
                                    .then(|| v.trim().parse::<usize>().ok())?
                            })
                            .unwrap_or(0);
                        if buf.len() >= head_end + 4 + len {
                            break;
                        }
                    }
                }
                let reply = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                s.write_all(reply.as_bytes()).unwrap();
                seen.push(String::from_utf8_lossy(&buf).into_owned());
            }
            seen
        });
        (url, h)
    }

    /// A server that only knows `text`/`json_object` (the evaluation's llama.cpp Python
    /// server answered `json_schema` with HTTP 500 naming `response_format`): the client
    /// steps down once per mode, keeps what worked and says so.
    #[test]
    fn a_rejected_json_schema_falls_back_to_json_object_then_none() {
        let reject = r#"{"error":{"message":"1 validation error: ('body', 'response_format', 'type'): Input should be 'text' or 'json_object'"}}"#.to_owned();
        let ok = r#"{"choices":[{"message":{"content":"{\"action\":\"done\"}"}}]}"#.to_owned();
        let req = ModelRequest {
            user: "u".into(),
            json_schema: Some(jarvis_agent::action_json_schema()),
            ..ModelRequest::default()
        };
        let (url, h) = serve_seq(vec![
            ("500 Internal Server Error", reject.clone()),
            ("200 OK", ok.clone()),
            ("200 OK", ok.clone()),
        ]);
        let mut m = HttpModel::new(&url, "stub");
        assert_eq!(m.response_format(), None);
        assert!(m.generate(&req).unwrap().text.contains("done"));
        assert_eq!(m.format(), ResponseFormat::JsonObject);
        assert_eq!(m.response_format().as_deref(), Some("json_object"));
        let note = m.take_note().unwrap();
        assert!(
            note.contains("rejected response_format json_schema"),
            "{note}"
        );
        // The next request goes straight to json_object.
        assert!(m.generate(&req).is_ok());
        assert_eq!(m.take_note(), None);
        let sent = h.join().unwrap();
        assert_eq!(sent.len(), 3);
        assert!(sent[0].contains("\"type\":\"json_schema\""), "{}", sent[0]);
        assert!(sent[1].contains("\"type\":\"json_object\""), "{}", sent[1]);
        assert!(sent[2].contains("\"type\":\"json_object\""));

        // Rejected twice: no response_format at all. An unrelated error is not retried.
        let (url, h) = serve_seq(vec![
            ("400 Bad Request", reject.clone()),
            (
                "400 Bad Request",
                "{\"error\":\"json_object unsupported\"}".to_owned(),
            ),
            ("200 OK", ok),
            (
                "500 Internal Server Error",
                "{\"error\":\"out of memory\"}".to_owned(),
            ),
        ]);
        let mut m = HttpModel::new(&url, "stub");
        assert!(m.generate(&req).is_ok());
        assert_eq!(m.response_format().as_deref(), Some("none"));
        let e = m.generate(&req).unwrap_err();
        assert!(e.to_string().contains("out of memory"), "{e}");
        let sent = h.join().unwrap();
        assert!(!sent[2].contains("response_format"), "{}", sent[2]);
        assert!(!sent[3].contains("response_format"));
    }

    /// The core's grammar goes out as llama.cpp's `grammar` field, without a response format,
    /// and sampling is only sent when asked for.
    #[test]
    fn gbnf_mode_sends_the_grammar_and_no_response_format() {
        let req = ModelRequest {
            grammar: Some(jarvis_agent::action_gbnf()),
            json_schema: Some(jarvis_agent::action_json_schema()),
            ..ModelRequest::default()
        };
        let m = HttpModel::new("http://localhost:1/v1", "x");
        let b = body(&m.with_gbnf(), &req);
        assert_eq!(b["grammar"], jarvis_agent::action_gbnf());
        assert!(b.get("response_format").is_none() && b.get("seed").is_none());
        assert_eq!(b["temperature"], 0);
        let m = HttpModel::new("http://localhost:1/v1", "x");
        let b = body(&m.with_gbnf().with_sampling(0.3, Some(7)), &req);
        assert_eq!((&b["temperature"], &b["seed"]), (&json!(0.3), &json!(7)));
        let plain = body(&HttpModel::new("http://localhost:1/v1", "x"), &req);
        assert!(plain.get("grammar").is_none() && plain.get("response_format").is_some());
    }

    /// A server that ignores the grammar is found out; one that enforces it passes.
    #[test]
    fn check_grammar_tells_an_ignored_grammar_from_an_enforced_one() {
        for (reply, ok) in [("<42>", true), ("Hello there!", false), ("<4>", false)] {
            let body = json!({"choices": [{"message": {"content": reply}}]}).to_string();
            let (url, h) = serve_once("200 OK", &body);
            let mut m = HttpModel::new(&url, "stub").with_gbnf();
            assert_eq!(m.check_grammar().is_ok(), ok, "{reply}");
            assert!(h.join().unwrap().contains("\"grammar\":\"root ::="));
            assert_eq!(m.format(), ResponseFormat::Gbnf);
        }
    }

    #[test]
    fn usage_counts_tokens_and_what_the_cache_saved() {
        let body = r#"{"usage":{"prompt_tokens":759,"completion_tokens":30},
            "timings":{"prompt_n":135,"cache_n":624,"prompt_ms":2410.6,"predicted_ms":5172.2}}"#;
        let u = HttpModel::parse_usage(body).unwrap();
        assert_eq!((u.prompt_tokens, u.evaluated_tokens), (759, 135));
        assert_eq!((u.reply_tokens, u.prompt_ms, u.reply_ms), (30, 2411, 5172));
        // A server without timings: every prompt token counts as evaluated.
        let u = HttpModel::parse_usage(r#"{"usage":{"prompt_tokens":10}}"#).unwrap();
        assert_eq!((u.evaluated_tokens, u.prompt_ms), (10, 0));
        assert!(HttpModel::parse_usage("{}").is_none());
    }

    #[test]
    fn http_errors_and_dead_servers_are_model_errors() {
        let (url, h) = serve_once("500 Internal Server Error", "{\"error\":\"boom\"}");
        let mut m = HttpModel::new(&url, "stub");
        let e = m.generate(&ModelRequest::default()).unwrap_err();
        h.join().unwrap();
        assert!(e.to_string().contains("HTTP 500"), "{e}");
        let mut dead = HttpModel::new("http://127.0.0.1:1/v1", "stub")
            .with_timeout(Duration::from_millis(500));
        assert!(matches!(
            dead.generate(&ModelRequest::default()),
            Err(ModelError::Http(_))
        ));
    }
}
