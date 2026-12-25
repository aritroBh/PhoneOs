//! What is checked about a grammar before llama.cpp's parser sees it.
//!
//! The parser refuses most mistakes itself, with an error. These it does not survive:
//!
//! * parentheses nested very deep: it calls itself for each level until the stack is full;
//! * `{3,1}`, at most fewer than at least: it counts the difference down past zero and
//!   allocates until the memory is full;
//! * an empty grammar: it takes that for no grammar, and the reply would be free;
//! * a rule that comes back to itself behind something that can be empty: it goes round in it
//!   until the memory is full. That one is found where the grammar is read (`Forced::loops`).
//!
//! This guards against mistakes, not against somebody who means harm: `((("a"?){100}){100}){100}`
//! can go on in a million ways, llama.cpp keeps each of them, and nothing here notices. Only the
//! core writes grammars, and never such ones.

/// How deep parentheses may be nested. The core's grammar nests 6 deep.
const DEEPEST: usize = 100;
/// The longest grammar taken, in bytes. The core's has 2 600 without native tools.
const LONGEST: usize = 200_000;

/// The reason a grammar cannot be given to the parser, if there is one.
pub(crate) fn check(grammar: &str) -> Result<(), String> {
    if grammar.trim().is_empty() {
        return Err("it is empty".to_owned());
    }
    if grammar.len() > LONGEST {
        return Err(format!("it is longer than {LONGEST} bytes"));
    }
    if grammar.contains('\0') {
        return Err("it holds a zero character".to_owned());
    }
    let mut depth = 0usize;
    // The character that ends the text, set of characters or comment we are in.
    let mut until: Option<char> = None;
    let mut rest = grammar.chars();
    while let Some(c) = rest.next() {
        match (until, c) {
            (Some('"' | ']'), '\\') => {
                rest.next();
            }
            (Some(end), _) if c == end => until = None,
            (Some(_), _) => {}
            (None, '"') => until = Some('"'),
            (None, '[') => until = Some(']'),
            (None, '#') => until = Some('\n'),
            (None, '(') => {
                depth += 1;
                if depth > DEEPEST {
                    return Err(format!(
                        "its parentheses are nested more than {DEEPEST} deep"
                    ));
                }
            }
            (None, ')') => depth = depth.saturating_sub(1),
            (None, '{') => {
                if let Some((least, most)) = bounds(rest.as_str()) {
                    if most < least {
                        return Err(format!(
                            "a repetition of at least {least} and at most {most}"
                        ));
                    }
                }
            }
            (None, _) => {}
        }
    }
    Ok(())
}

/// The two numbers of a repetition, given what follows its `{`. `None` for the other forms,
/// and for mistakes the parser reports itself.
fn bounds(text: &str) -> Option<(u64, u64)> {
    let (inside, _) = text.split_once('}')?;
    let (least, most) = inside.split_once(',')?;
    // A number too large for the type is larger than any that is allowed.
    let number = |t: &str| {
        let t = t.trim();
        (!t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()))
            .then(|| t.parse().unwrap_or(u64::MAX))
    };
    Some((number(least)?, number(most)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_parser_can_take_passes() {
        for g in [
            "root ::= \"yes\" | \"no\"",
            "root ::= \"a\"{3} \"b\"{0,200} \"c\"{2,} [d]{ 1 , 4 } \"e\"{3,3}",
            // Mistakes it reports itself.
            "root ::= (",
            "root ::= \"a\"{x,1} \"a\"{,} \"a\"{1,",
            // Not repetitions and not parentheses.
            "root ::= \"{3,1}\" [{3,1}] \"\\\"{3,1}\" [\\]{3,1}] # {3,1} \" ( [\n",
            &format!("root ::= \"{}\"", "(".repeat(1_000)),
            &"root ::= (\"a\")\n".repeat(1_000),
            // Just as deep and just as long as allowed.
            &format!("root ::= {}\"a\"", "(".repeat(DEEPEST)),
            &"x".repeat(LONGEST),
        ] {
            assert_eq!(check(g), Ok(()), "{g:.60}");
        }
    }

    #[test]
    fn what_it_does_not_survive_is_refused_with_a_reason() {
        let deep = format!("root ::= {}\"a\"", "(".repeat(DEEPEST + 1));
        let long = "x".repeat(LONGEST + 1);
        for (g, reason) in [
            ("", "empty"),
            (" \n\t", "empty"),
            ("root ::= \"a\"{3,1}", "at least 3 and at most 1"),
            ("root ::= # \"\n \"a\"{ 5 , 0 }", "at least 5 and at most 0"),
            ("root ::= \"a\"{99999999999999999999999,7}", "at most 7"),
            ("root ::= \"a\"\0", "zero character"),
            (deep.as_str(), "nested"),
            (long.as_str(), "longer"),
        ] {
            let e = check(g).unwrap_err();
            assert!(e.contains(reason), "{e}");
        }
    }
}
