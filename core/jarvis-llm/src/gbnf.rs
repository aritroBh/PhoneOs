//! What is checked about a grammar before llama.cpp's parser sees it.
//!
//! The parser refuses most mistakes itself, with an error. These it does not survive:
//!
//! * parentheses nested very deep: it calls itself for each level until the stack is full;
//! * `{3,1}`, at most fewer than at least: it counts the difference down past zero and
//!   allocates until the memory is full;
//! * a rule that comes back to itself behind something that can be empty: it goes round in it
//!   until the memory is full;
//! * an empty grammar: it takes that for no grammar, and the reply would be free.
//!
//! Looking for these in the text is not enough: whoever takes a comment for longer than the parser
//! does, for example, overlooks what stands behind it. So the parser only gets what the engine has
//! read itself, to the end (`forced.rs`).
//!
//! This guards against mistakes, not against somebody who means harm: `((("a"?){100}){100}){100}`
//! can go on in a million ways, llama.cpp keeps each of them, and nothing here notices. Only the
//! core writes grammars, and never such ones.

use crate::forced::Forced;

/// The longest grammar taken, in bytes. The core's has 3 400 with native tools.
const LONGEST: usize = 200_000;

/// The reason a grammar cannot be given to the parser, if there is one.
pub(crate) fn check(grammar: &str) -> Result<(), String> {
    if grammar.trim().is_empty() {
        return Err("it is empty".to_owned());
    }
    if grammar.len() > LONGEST {
        return Err(format!("it is longer than {LONGEST} bytes"));
    }
    if Forced::new(grammar)?.loops() {
        return Err("a rule comes back to itself at its start".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_parser_can_take_passes() {
        let deep = |n: usize| format!("root ::= {}\"a\"{}", "(".repeat(n), ")".repeat(n));
        for g in [
            "root ::= \"yes\" | \"no\"",
            "root ::= \"a\"{3} \"b\"{0,200} \"c\"{2,} [d]{ 1 , 4 } \"e\"{3,3}",
            // Not repetitions and not parentheses.
            "root ::= \"{3,1}\" [{3,1}] \"\\\"{3,1}\" [\\]{3,1}] # {3,1} \" ( [\n",
            &format!("root ::= \"{}\"", "(".repeat(1_000)),
            &"root ::= (\"a\")\n".repeat(1_000),
            // Just as deep and just as long as allowed.
            &deep(100),
            &format!("root ::= \"{}\"", "x".repeat(LONGEST - 11)),
        ] {
            assert_eq!(check(g), Ok(()), "{g:.60}");
        }
    }

    #[test]
    fn what_it_does_not_survive_is_refused_with_a_reason() {
        let deep = format!("root ::= # \r{}\"a\"", "(".repeat(101));
        let long = "x".repeat(LONGEST + 1);
        for (g, reason) in [
            ("", "empty"),
            (" \n\t", "empty"),
            ("root ::= \"a\"{3,1} \"b\"", "before \" \\\"b"),
            ("root ::= # \"\n \"a\"{ 5 , 0 }", "cannot read"),
            ("root ::= \"a\"{99999999999999999999999,7}", "cannot read"),
            ("root ::= \"a\"\0", "cannot read"),
            ("root ::= <|\"|> \"a\"{3,1}", "before \"<|"),
            ("start ::= \"a\"", "root"),
            ("root ::= \"a\"? root", "comes back"),
            (deep.as_str(), "cannot read"),
            (long.as_str(), "longer"),
        ] {
            let e = check(g).unwrap_err();
            assert!(e.contains(reason), "{g:.60}: {e}");
        }
    }
}
