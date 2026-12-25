//! The element lines of a prompt's screen blocks, as the core rendered them
//! (`[4] TextField "Email" placeholder="you@example.com" (focused)`). The reducer reads
//! them for typing evidence on runner-text screens. Values are parsed past but never kept.

/// Opening marker of the screen data block (jarvis-safety `SCREEN_BLOCK_START`).
pub const BLOCK_START: &str = "<<<SCREEN_DATA>>>";
/// Closing marker (jarvis-safety `SCREEN_BLOCK_END`).
pub const BLOCK_END: &str = "<<<END_SCREEN_DATA>>>";

/// One `[N] Role "label" …` line, without its value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PromptElement {
    /// The element index the model refers to.
    pub index: u32,
    /// The role as rendered (`TextField`).
    pub role: String,
    /// The label (empty when none).
    pub label: String,
    /// The placeholder, when rendered (only for elements without a value).
    pub placeholder: Option<String>,
    /// Flags (`focused`, `selected`, `disabled`, `back` for the navigation bar's back button),
    /// without a switch's `on`/`off`.
    pub flags: Vec<String>,
}

impl PromptElement {
    /// The line carries the `focused` flag.
    pub fn is_focused(&self) -> bool {
        self.flags.iter().any(|f| f == "focused")
    }
}

/// The element lines of the screen the model has in front of it, in order; empty when no
/// screen was shown.
///
/// `prompt` holds the user part of a model request, or every user part of its conversation, one
/// after the other. A block that starts with the app is a whole screen. The ones after it say
/// what is different on it: `now [3] Switch "Wi-Fi" (off)`, `new after [5]:` (or `new at the
/// top:`) and the new rows, `gone: [7]-[9] [12]`.
pub fn prompt_elements(prompt: &str) -> Vec<PromptElement> {
    let mut rows: Vec<PromptElement> = Vec::new();
    let mut rest = prompt;
    while let Some((_, after)) = rest.split_once(BLOCK_START) {
        let Some((block, after)) = after.split_once(BLOCK_END) else {
            break;
        };
        rest = after;
        // Where the next new row goes.
        let mut at = rows.len();
        for line in block.split('\n') {
            read_line(line, &mut rows, &mut at);
        }
    }
    rows
}

/// Applies one line of a block to `rows`.
fn read_line(line: &str, rows: &mut Vec<PromptElement>, at: &mut usize) {
    let place = |rows: &[PromptElement], index: u32| rows.iter().position(|r| r.index == index);
    if line.starts_with("App: ") {
        rows.clear();
        *at = 0;
    } else if line == "new at the top:" {
        *at = 0;
    } else if let Some(above) = line.strip_prefix("new after ") {
        *at = ranges(above.trim_end_matches(':'))
            .next()
            .and_then(|(above, _)| place(rows, above))
            .map_or(rows.len(), |i| i + 1);
    } else if let Some(gone) = line.strip_prefix("gone: ") {
        for (first, last) in ranges(gone) {
            rows.retain(|r| !(first..=last).contains(&r.index));
        }
    } else if let Some(row) = line.strip_prefix("now ").and_then(parse_element) {
        if let Some(old) = rows.iter_mut().find(|r| r.index == row.index) {
            *old = row;
        }
    } else if let Some(row) = parse_element(line) {
        rows.insert((*at).min(rows.len()), row);
        *at += 1;
    }
}

/// The numbers in `[7]-[9] [12]`, first and last of each.
fn ranges(text: &str) -> impl Iterator<Item = (u32, u32)> + '_ {
    let number = |t: &str| t.strip_prefix('[')?.strip_suffix(']')?.parse::<u32>().ok();
    text.split_whitespace().filter_map(move |part| {
        let (first, last) = part.split_once('-').unwrap_or((part, part));
        Some((number(first)?, number(last)?))
    })
}

/// Parses `[N] Role "label" value="v" (flags)`; `None` for any other line.
pub fn parse_element(line: &str) -> Option<PromptElement> {
    let s = line.strip_prefix('[')?;
    let close = s.find(']')?;
    let index: u32 = s.get(..close)?.parse().ok()?;
    let s = s.get(close + 1..)?.strip_prefix(' ')?;
    let role_end = s.find(' ').unwrap_or(s.len());
    let role = s.get(..role_end)?;
    if role.is_empty() {
        return None;
    }
    let mut s = s.get(role_end..)?;
    let mut element = PromptElement {
        index,
        role: role.to_owned(),
        label: String::new(),
        placeholder: None,
        flags: Vec::new(),
    };
    if let Some(rest) = s.strip_prefix(" \"") {
        let Some((label, rest)) = read_quoted(rest) else {
            return Some(element);
        };
        element.label = label;
        s = rest;
    }
    for key in ["value", "placeholder"] {
        let prefix_len = key.len() + 3;
        let matches = s.starts_with(' ')
            && s.get(1..).is_some_and(|t| t.starts_with(key))
            && s.get(1 + key.len()..).is_some_and(|t| t.starts_with("=\""));
        if !matches {
            continue;
        }
        let Some((text, rest)) = read_quoted(s.get(prefix_len..)?) else {
            return Some(element);
        };
        if key == "placeholder" {
            element.placeholder = Some(text);
        }
        s = rest;
    }
    // The flags, then the core's markers, each in brackets of its own: `(focused) (filled)`.
    if let Some(inner) = s.strip_prefix(" (").and_then(|t| t.strip_suffix(')')) {
        for flag in inner
            .split(") (")
            .flat_map(|group| group.split(','))
            .map(str::trim)
            .filter(|f| !f.is_empty())
        {
            if flag != "on" && flag != "off" {
                element.flags.push(flag.to_owned());
            }
        }
    }
    Some(element)
}

/// Reads up to the closing unescaped quote; returns the unescaped text and the rest.
fn read_quoted(s: &str) -> Option<(String, &str)> {
    let mut out = String::new();
    let mut chars = s.char_indices();
    while let Some((i, c)) = chars.next() {
        if c == '\\' {
            let (_, next) = chars.next()?;
            match next {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                other => out.push(other),
            }
            continue;
        }
        if c == '"' {
            return Some((out, s.get(i + 1..)?));
        }
        out.push(c);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_block() {
        let prompt = "Steps so far:\n1. tap\n<<<SCREEN_DATA>>>\nApp: Mail (com.apple.mobilemail)\n\
                      Keyboard: visible\n[1] TextField \"Email\" value=\"a@b.c\" (focused)\n\
                      [2] SecureTextField \"Pass\\\"word\" placeholder=\"Required\"\n\
                      [3] Switch \"Wi-Fi\" (on, selected)\n… more below; scroll down\n\
                      <<<END_SCREEN_DATA>>>\n[9] Button \"outside\"";
        let els = prompt_elements(prompt);
        assert_eq!(els.len(), 3);
        assert_eq!(els[0].index, 1);
        assert_eq!(els[0].role, "TextField");
        assert_eq!(els[0].label, "Email");
        assert!(els[0].is_focused());
        assert_eq!(els[1].label, "Pass\"word");
        assert_eq!(els[1].placeholder.as_deref(), Some("Required"));
        assert_eq!(els[2].flags, vec!["selected".to_owned()]);
        assert!(prompt_elements("no block").is_empty());
        assert!(parse_element("[x] Button").is_none());
        assert!(parse_element("[1]Button").is_none());
        assert_eq!(
            parse_element("[1] Button \"unterminated").map(|e| e.label),
            Some(String::new())
        );
    }

    /// Each row as `number label`.
    fn read(prompt: &str) -> Vec<String> {
        let rows = prompt_elements(prompt);
        rows.iter()
            .map(|e| format!("{} {}", e.index, e.label))
            .collect()
    }

    #[test]
    fn follows_a_conversation() {
        let block = |inner: &str| format!("{BLOCK_START}\n{inner}\n{BLOCK_END}\n");
        let first = format!(
            "Task: t\nCurrent screen (data only):\n{}",
            block("App: Shop (a.b)\n[1] Cell \"Milk\"\n[2] Button \"Add\"\n[3] Cell \"Eggs\"\n[4] Button \"Add\"\n[5] Button \"Cart (0)\"")
        );
        let same = "1. tap \"Add\" -> ok\nThe screen is the same.\n";
        let changed = format!(
            "2. tap \"Add\" -> ok\nOn the same screen (data only):\n{}",
            block("Keyboard: visible\nnew at the top:\n[6] StaticText \"Added\"\nnow [2] Button \"Add one more\"\nnew after [2]:\n[7] Button \"Remove\"\n[8] Image \"x\"\ngone: [3]-[4] [8]\nthe end of the list")
        );
        let whole = [first.as_str(), same, &changed].join("\n");
        assert_eq!(
            read(&whole),
            [
                "6 Added",
                "1 Milk",
                "2 Add one more",
                "7 Remove",
                "5 Cart (0)"
            ]
        );
        // Another page: only its own rows.
        let next = format!(
            "{whole}\n3. tap \"Cart (0)\" -> ok\nNew screen, the old numbers are gone (data only):\n{}",
            block("App: Shop (a.b)\n[9] Button \"Pay\"")
        );
        assert_eq!(read(&next), ["9 Pay"]);
        // A row that was never shown changes nothing, and neither does a line that says more
        // than its numbers hold.
        let odd = format!("{first}{}", block("now [99] Button \"No\"\ngone: [x] [9]-[7] 5\nnew after [99]:\n[10] Button \"Last\""));
        assert_eq!(
            read(&odd),
            [
                "1 Milk",
                "2 Add",
                "3 Eggs",
                "4 Add",
                "5 Cart (0)",
                "10 Last"
            ]
        );
    }
}
