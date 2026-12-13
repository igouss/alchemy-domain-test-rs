//! A failure is a value: no `Result` in the workspace's own code fails with text. Its error is a
//! type that says what went wrong, with the parts a caller may branch on, and its `Display` is
//! the text a report shows. Read by its tokens, outside comments and literals, so an alias of
//! `String` passes it: a tripwire, not a proof.

use crate::Fallible;
use crate::rules::{Found, has_extension};

/// The directories of the code it reads: each crate's own source.
const READ: [&str; 4] = ["src/", "derive/src/", "wasm/src/", "xtask/src/"];

/// The error types that are text, by their paths' last segments: owned, boxed, or borrowed or
/// owned. A tuple that holds one is too.
const TEXT: [&str; 3] = ["String", "Box<str>", "Cow<str>"];

/// The paths the types of [`TEXT`] may be written with.
const PATHS: [&str; 6] = [
    "std::string::",
    "alloc::string::",
    "std::boxed::",
    "alloc::boxed::",
    "std::borrow::",
    "alloc::borrow::",
];

/// Each `Result` in the files under [`READ`] whose error is text: `file:line: the type`.
pub(crate) fn check(files: &[String]) -> Fallible<Found> {
    let mut found = Found::new();
    for file in files {
        if !(READ.iter().any(|dir| file.starts_with(dir)) && has_extension(file, "rs")) {
            continue;
        }
        let text = std::fs::read_to_string(crate::root()?.join(file))?;
        for (line, result) in text_errors(&text) {
            found.push(format!("{file}:{line}: {result} fails with text: give it an error type"));
        }
    }
    Ok(found)
}

/// Each `Result<T, E>` in `source` whose `E` is text, with its line.
fn text_errors(source: &str) -> Vec<(usize, String)> {
    let code = code_only(source);
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(at) = code[from..].find("Result").map(|at| from + at) {
        from = at + "Result".len();
        let before = code[..at].chars().next_back();
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let rest = code[from..].trim_start();
        let Some(arguments) = rest.strip_prefix('<').and_then(arguments) else { continue };
        if let [_, error] = arguments.as_slice()
            && is_text(error)
        {
            let line = code[..at].matches('\n').count() + 1;
            found.push((line, format!("Result<{}>", arguments.join(", "))));
        }
    }
    found
}

/// Whether an error type is text, or a tuple that holds text.
fn is_text(error: &str) -> bool {
    let mut bare: String = error.chars().filter(|c| !c.is_whitespace()).collect();
    if let Some(inner) = bare.strip_prefix('(').and_then(|rest| rest.strip_suffix(')')) {
        let parts = arguments(&format!("{inner}>"));
        return parts.is_some_and(|parts| parts.iter().any(|part| is_text(part)));
    }
    for path in PATHS {
        bare = bare.replace(path, "");
    }
    if let Some((_, rest)) = bare.strip_prefix("Cow<'").and_then(|rest| rest.split_once(',')) {
        bare = format!("Cow<{rest}");
    }
    TEXT.contains(&bare.as_str())
}

/// The arguments of a generic list whose `<` is already read, up to its `>`, split at its own
/// commas; `None` when it does not close.
fn arguments(after: &str) -> Option<Vec<String>> {
    let mut parts = vec![String::new()];
    let mut depth = 0_usize;
    let mut previous = ' ';
    for c in after.chars() {
        match c {
            '<' | '(' | '[' => depth += 1,
            '>' if previous == '-' => {}
            '>' | ')' | ']' if depth == 0 => {
                return (c == '>').then(|| parts.iter().map(|p| p.trim().to_string()).collect());
            }
            '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(String::new());
                previous = c;
                continue;
            }
            _ => {}
        }
        if let Some(part) = parts.last_mut() {
            part.push(c);
        }
        previous = c;
    }
    None
}

/// `source` with each comment and each string and character literal blanked to spaces, its line
/// breaks kept: what is left is code.
fn code_only(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let blank = |out: &mut String, c: char| out.push(if c == '\n' { '\n' } else { ' ' });
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                blank(&mut out, chars[i]);
                i += 1;
            }
        } else if c == '/' && next == Some('*') {
            let mut depth = 0;
            while i < chars.len() {
                if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    depth += 1;
                    out.push_str("  ");
                    i += 2;
                } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    out.push_str("  ");
                    i += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    blank(&mut out, chars[i]);
                    i += 1;
                }
            }
        } else if c == 'r' && matches!(next, Some('"' | '#')) && !ident_before(&chars, i) {
            let hashes = chars[i + 1..].iter().take_while(|c| **c == '#').count();
            if chars.get(i + 1 + hashes) != Some(&'"') {
                out.push(c);
                i += 1;
                continue;
            }
            let end: String =
                std::iter::once('"').chain(std::iter::repeat_n('#', hashes)).collect();
            let body = i + 2 + hashes;
            let close = chars[body..]
                .windows(end.chars().count())
                .position(|w| w.iter().copied().eq(end.chars()))
                .map_or(chars.len(), |at| body + at + end.chars().count());
            for &c in &chars[i..close] {
                blank(&mut out, c);
            }
            i = close;
        } else if c == '"' {
            blank(&mut out, c);
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                if chars[i] == '\\' {
                    blank(&mut out, chars[i]);
                    i += 1;
                }
                if let Some(&c) = chars.get(i) {
                    blank(&mut out, c);
                }
                i += 1;
            }
            if i < chars.len() {
                blank(&mut out, chars[i]);
                i += 1;
            }
        } else if c == '\'' && (next == Some('\\') || chars.get(i + 2) == Some(&'\'')) {
            let escaped = usize::from(next == Some('\\'));
            let from = (i + 2 + escaped).min(chars.len());
            let close = chars[from..]
                .iter()
                .position(|c| *c == '\'')
                .map_or(chars.len(), |at| from + at + 1);
            for &c in &chars[i..close] {
                blank(&mut out, c);
            }
            i = close;
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// Whether the character before `at` continues an identifier: `r` there is not a raw string's.
fn ident_before(chars: &[char], at: usize) -> bool {
    at.checked_sub(1)
        .and_then(|before| chars.get(before))
        .is_some_and(|c| c.is_alphanumeric() || *c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(source: &str) -> Vec<String> {
        text_errors(source).into_iter().map(|(line, result)| format!("{line}: {result}")).collect()
    }

    #[test]
    fn a_result_that_fails_with_text_is_found_however_it_is_nested() {
        let source = "fn a() -> Result<(), String> {}\n\
            fn b() -> Result<Result<u8, E>, std::string::String> {}\n\
            type C = Rc<dyn Fn(&X) -> Result<T, String>>;\n\
            fn d() -> io::Result<()> {}\n\
            fn e() -> Result<BTreeMap<String, u8>, Error> {}\n\
            fn f() -> Result<(), (String, String)> {}\n\
            fn g() -> Result<(), Box<str>> {}\n\
            fn h() -> Result<(), std::borrow::Cow<'static, str>> {}\n";
        assert_eq!(
            found(source),
            [
                "1: Result<(), String>",
                "2: Result<Result<u8, E>, std::string::String>",
                "3: Result<T, String>",
                "6: Result<(), (String, String)>",
                "7: Result<(), Box<str>>",
                "8: Result<(), std::borrow::Cow<'static, str>>",
            ]
        );
    }

    #[test]
    fn comments_and_literals_are_not_code() {
        let source = "// Result<(), String>\n/* Result<(), String> */\n\
            let s = \"Result<(), String>\";\nlet r = r#\"Result<(), String>\"#;\n\
            let c = ['\"', '\\'', '\\\\']; fn h<'a>(x: &'a str) -> Result<(), String> {}\n";
        assert_eq!(found(source), ["5: Result<(), String>"]);
    }

    #[test]
    fn a_name_that_ends_in_result_is_not_result_nor_is_text_it_returns() {
        let source = "fn a() -> MyResult<(), String> {}\nfn b() -> Result<String, Error> {}\n\
            fn c() -> Result<(), String> {}\n";
        assert_eq!(found(source), ["3: Result<(), String>"]);
    }
}
