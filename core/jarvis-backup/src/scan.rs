//! A look over JSON text before anything parses it.
//!
//! A parser makes one object in memory per value, and an object is far larger than its text:
//! the two characters `{}` become several hundred bytes. A small file written to do harm could
//! fill the phone's memory that way. This pass reads the text once, stores nothing, and stops
//! at the first limit, so whatever is parsed afterwards has a known size. Nothing in a backup
//! is compressed, so there is no other way for a small file to become a large one.

/// Most containers inside each other. The deepest part Jarvis writes has 8 (a learned
/// routine's typed text).
pub(crate) const MAX_DEPTH: usize = 16;

/// How large one part may be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Limits {
    /// Bytes of text.
    pub bytes: usize,
    /// Values: every container, and every further element or field in one.
    pub values: usize,
}

/// Whether `json` stays inside `limits` and [`MAX_DEPTH`]. Says nothing about whether it is
/// valid JSON: the parser does that.
pub(crate) fn fits(json: &str, limits: Limits) -> bool {
    if json.len() > limits.bytes {
        return false;
    }
    let mut depth = 0usize;
    let mut values = 1usize;
    let mut in_string = false;
    let mut escaped = false;
    for b in json.bytes() {
        if in_string {
            match b {
                _ if escaped => escaped = false,
                b'\\' => escaped = true,
                b'"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match b {
            b'"' => in_string = true,
            b'{' | b'[' => {
                depth += 1;
                values += 1;
            }
            b'}' | b']' => depth = depth.saturating_sub(1),
            b',' => values += 1,
            _ => {}
        }
        if depth > MAX_DEPTH || values > limits.values {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const SMALL: Limits = Limits {
        bytes: 1_000,
        values: 10,
    };

    #[test]
    fn counts_values_and_depth_outside_strings_only() {
        assert!(fits(r#"{"a":[1,2,3],"b":"[[[[,,,,,,,,,,,,{{{{"}"#, SMALL));
        assert!(fits(r#"["a\"[,,,,,,,,,,,,","\\"]"#, SMALL));
        // One container and eight further elements beside it, then one more.
        assert!(fits("[0,0,0,0,0,0,0,0,0]", SMALL));
        assert!(!fits("[0,0,0,0,0,0,0,0,0,0]", SMALL));
        assert!(!fits("[{},{},{},{},{}]", SMALL));
    }

    #[test]
    fn depth_and_length_have_limits() {
        let wide = Limits {
            bytes: 1_000,
            values: 1_000,
        };
        assert!(fits(&"[".repeat(MAX_DEPTH), wide));
        assert!(!fits(&"[".repeat(MAX_DEPTH + 1), wide));
        assert!(fits(&" ".repeat(1_000), wide));
        assert!(!fits(&" ".repeat(1_001), wide));
        // Closing what was never opened is the parser's business, not a panic here.
        assert!(fits("]]]}}}", wide));
    }
}
