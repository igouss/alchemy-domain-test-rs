//! The test cases of an upstream TypeScript test file, read from its text: each `it`, `test`,
//! `describe` or `layer(..)` call at the top level or directly in a describe's callback, named as
//! vitest names it, its describes' titles and its own joined by spaces. What it cannot read exactly (a
//! title that is not a plain string, `.each`, a test call in a loop, a condition or a
//! function, tests an imported file declares) is a problem at its line: it never guesses.

mod tokens;

use std::collections::BTreeSet;
use tokens::{Token, tokens};

/// The names that start a test call, and the members a chain of them may hold: each that takes
/// its own arguments before the title's call (`skipIf(..)("title")`) is in `CURRIED`. `layer`
/// starts one too, as `@alchemy.run/test`'s `layer(services)("title", (it) => ..)`, a describe.
const CALLS: [&str; 5] = ["describe", "suite", "it", "test", "layer"];
const MEMBERS: [&str; 10] = [
    "effect",
    "live",
    "scoped",
    "scopedLive",
    "skip",
    "only",
    "todo",
    "fails",
    "concurrent",
    "sequential",
];
const CURRIED: [&str; 3] = ["skipIf", "runIf", "layer"];

/// The modules a test file takes its test functions from.
pub(crate) const TEST_MODULES: [&str; 4] =
    ["vitest", "@effect/vitest", "bun:test", "@alchemy.run/test"];

/// The cases `text` declares, in order, and each problem that keeps one from being read. Its
/// relative imports, for the caller to check that they declare no tests.
pub(crate) struct Read {
    pub(crate) cases: Vec<String>,
    pub(crate) problems: Vec<String>,
    pub(crate) imports: Vec<String>,
}

/// What a bracket that is open is.
enum Open {
    /// The parentheses of a call to `describe` (or `layer(..)`, `it.layer(..)`), with its title.
    Describe(String),
    /// The body of a describe's callback: a test call may sit directly in it.
    Body,
    Other,
}

pub(crate) fn read(text: &str) -> Read {
    walk(text, &[]).0
}

/// Whether the call at `tokens[at]` runs once where it stands: at the top level or directly in a
/// describe's callback, and not the body of a `for`, `while` or `if` head, an `else`, a `do`
/// or an arrow (`=>`) written without braces.
fn placed(tokens: &[(usize, Token)], at: usize, open: &[Open]) -> bool {
    let in_body = open.last().is_none_or(|open| matches!(open, Open::Body));
    let before = |back: usize| at.checked_sub(back).map(|before| &tokens[before].1);
    let headed = match before(1) {
        Some(Token::Ident(word)) => matches!(word.as_str(), "else" | "do"),
        Some(Token::Punct('>')) => before(2) == Some(&Token::Punct('=')),
        Some(Token::Punct(')')) => {
            let mut depth = 0_usize;
            let opened = (0..at).rev().find(|&back| {
                match tokens[back].1 {
                    Token::Punct(')') => depth += 1,
                    Token::Punct('(') => depth -= 1,
                    _ => {}
                }
                depth == 0
            });
            let head = opened.and_then(|opened| opened.checked_sub(1)).map(|back| &tokens[back].1);
            matches!(head, Some(Token::Ident(word)) if matches!(word.as_str(), "for" | "while" | "if"))
        }
        _ => false,
    };
    in_body && !headed
}

/// Whether `tokens[at..]` starts a call of `call` (a name's tokens and its `(`): neither a member
/// of something else (after a `.`) nor a function's declaration.
fn is_call(tokens: &[(usize, Token)], at: usize, call: &[Token]) -> bool {
    let before = at.checked_sub(1).map(|before| &tokens[before].1);
    let window = tokens.get(at..at + call.len()).map(|window| window.iter().map(|(_, t)| t));
    window.is_some_and(|window| window.eq(call.iter()))
        && !matches!(before, Some(Token::Punct('.')))
        && !matches!(before, Some(Token::Ident(word)) if word == "function")
}

/// The cases `text` declares, read as `read` does, and each call of `helper` (a token sequence
/// ending in its `(`, empty for none) with its line and whether it is placed where it runs once: at
/// the top level or directly in a describe's callback, not under a loop's, a condition's or an
/// arrow's head.
fn walk(text: &str, helper: &[Token]) -> (Read, Vec<(usize, bool)>) {
    let tokens = tokens(text);
    let mut helper_calls = Vec::new();
    let mut read = Read { cases: Vec::new(), problems: Vec::new(), imports: Vec::new() };
    let mut open: Vec<Open> = Vec::new();
    let mut at = 0;
    while let Some((line, token)) = tokens.get(at) {
        let after_dot = at > 0 && tokens[at - 1].1 == Token::Punct('.');
        if !helper.is_empty() && is_call(&tokens, at, helper) {
            helper_calls.push((*line, placed(&tokens, at, &open)));
        }
        match token {
            Token::Punct('(' | '[') => open.push(Open::Other),
            Token::Punct('{') => {
                let body = matches!(open.last(), Some(Open::Describe(_)));
                open.push(if body { Open::Body } else { Open::Other });
            }
            Token::Punct(')' | ']' | '}') => {
                open.pop();
            }
            Token::Ident(word) if word == "import" => imported(&tokens, at, &mut read),
            Token::Ident(word) if CALLS.contains(&word.as_str()) && !after_dot => {
                let assigned = at > 0 && matches!(tokens[at - 1].1, Token::Punct('=' | ':'));
                if assigned {
                    read.problems.push(format!("line {line}: `{word}` given another name"));
                } else if let Some(next) = call(&tokens, at, &open, &mut read) {
                    let titles = open.iter().filter_map(|open| match open {
                        Open::Describe(title) => Some(title.as_str()),
                        _ => None,
                    });
                    if let Some((title, describe)) = next.title {
                        let mut names: Vec<&str> = titles.collect();
                        names.push(&title);
                        if describe {
                            open.push(Open::Describe(title.clone()));
                        } else {
                            read.cases.push(names.join(" "));
                            open.push(Open::Other);
                        }
                    }
                    at = next.after;
                    continue;
                }
            }
            _ => {}
        }
        at += 1;
    }
    (read, helper_calls)
}

/// The plain strings of `text`: each string, and each template with no `${}`, its escapes read.
pub(crate) fn strings(text: &str) -> BTreeSet<String> {
    (tokens(text).into_iter())
        .filter_map(|(_, token)| match token {
            Token::Text(text) => text,
            _ => None,
        })
        .collect()
}

/// How many times `text` calls the function `name` (a member's path, as `test.provider`): the
/// name before a `(`, neither a member of something else (after a `.`) nor a function's
/// declaration. Each call must be placed where it runs once, as a test call must: one in a loop, a
/// condition or a function is a problem at its line, since how often it runs is not read.
pub(crate) fn calls(text: &str, name: &str) -> Result<usize, Vec<String>> {
    let parts: Vec<&str> = name.split('.').collect();
    let call: Vec<Token> = (parts.iter().enumerate())
        .flat_map(|(at, part)| {
            let after = if at + 1 == parts.len() { '(' } else { '.' };
            [Token::Ident((*part).to_string()), Token::Punct(after)]
        })
        .collect();
    let (_, helper_calls) = walk(text, &call);
    let why = "in a loop, a condition or a function, so how often it runs is not read";
    let misplaced: Vec<String> = (helper_calls.iter())
        .filter(|(_, placed)| !placed)
        .map(|(line, _)| format!("line {line}: `{name}` {why}"))
        .collect();
    if misplaced.is_empty() { Ok(helper_calls.len()) } else { Err(misplaced) }
}

/// A test call read: where reading goes on, and its title and whether it is a describe. With a
/// title, that is past the title, the call's `(` taken; without one, at a token not yet taken.
struct Call {
    after: usize,
    title: Option<(String, bool)>,
}

/// The test call that starts at `tokens[at]`, a name of `CALLS`; `None` when the name is
/// not called (an import's list, a parameter).
fn call(tokens: &[(usize, Token)], at: usize, open: &[Open], read: &mut Read) -> Option<Call> {
    let line = tokens[at].0;
    let mut chain = vec![ident(tokens, at)?];
    let mut next = at + 1;
    let mut describe = matches!(chain[0], "describe" | "suite" | "layer");
    if chain[0] == "layer" {
        next = past_arguments(tokens, next)?;
    }
    loop {
        match tokens.get(next).map(|(_, token)| token) {
            Some(Token::Punct('.')) => {
                let member = ident(tokens, next + 1)?;
                chain.push(member);
                next += 2;
                if CURRIED.contains(&member) {
                    describe |= member == "layer";
                    next = past_arguments(tokens, next)?;
                } else if !MEMBERS.contains(&member) {
                    let shown = chain.join(".");
                    read.problems
                        .push(format!("line {line}: `{shown}` is not a test call it reads"));
                    return Some(Call { after: next, title: None });
                }
            }
            Some(Token::Punct('(')) => break,
            _ if chain.len() == 1 => return None,
            _ => {
                read.problems.push(format!("line {line}: `{}` is not called", chain.join(".")));
                return Some(Call { after: next, title: None });
            }
        }
    }
    let shown = chain.join(".");
    if !placed(tokens, at, open) {
        let why = "in a loop, a condition or a function, so how often it runs is not read";
        read.problems.push(format!("line {line}: `{shown}` {why}"));
        return Some(Call { after: next, title: None });
    }
    let (Some((_, Token::Text(Some(title)))), Some((_, Token::Punct(',' | ')')))) =
        (tokens.get(next + 1), tokens.get(next + 2))
    else {
        read.problems.push(format!("line {line}: `{shown}`'s title is not a plain string"));
        return Some(Call { after: next, title: None });
    };
    let title = title.clone();
    Some(Call { after: next + 2, title: Some((title, describe)) })
}

fn ident(tokens: &[(usize, Token)], at: usize) -> Option<&str> {
    match tokens.get(at) {
        Some((_, Token::Ident(word))) => Some(word),
        _ => None,
    }
}

/// Past the parenthesised arguments that open at `tokens[at]`.
fn past_arguments(tokens: &[(usize, Token)], at: usize) -> Option<usize> {
    if tokens.get(at)?.1 != Token::Punct('(') {
        return None;
    }
    let mut depth = 0_usize;
    for (offset, (_, token)) in tokens.iter().enumerate().skip(at) {
        match token {
            Token::Punct('(') => depth += 1,
            Token::Punct(')') => {
                depth -= 1;
                if depth == 0 {
                    return Some(offset + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// An `import` at `tokens[at]`: a relative module is kept, and a namespace or a renamed test
/// function from a test module is a problem, since its calls are not read.
fn imported(tokens: &[(usize, Token)], at: usize, read: &mut Read) {
    let line = tokens[at].0;
    let end = (tokens.iter().skip(at))
        .position(|(_, token)| matches!(token, Token::Text(_)) || *token == Token::Punct(';'))
        .map_or(tokens.len(), |offset| at + offset);
    let Some((_, Token::Text(Some(module)))) = tokens.get(end) else { return };
    if module.starts_with('.') {
        read.imports.push(module.clone());
    }
    if !TEST_MODULES.iter().any(|test| module == test || module.starts_with(&format!("{test}/"))) {
        return;
    }
    let words = &tokens[at..end];
    let renamed = words.windows(2).any(|pair| {
        matches!((&pair[0].1, &pair[1].1), (Token::Ident(word), Token::Ident(next))
            if next == "as" && CALLS.contains(&word.as_str()))
    });
    if renamed || words.iter().any(|(_, token)| *token == Token::Punct('*')) {
        read.problems
            .push(format!("line {line}: test functions of {module} imported under another name"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELPER: &str = r#"
const scenario = (name: string, run: Run) => it.effect(name, () => run());
function scenario2(name: string) {}
describe("Domain backfill (simulated)", () => {
  scenario("one source, one key", (sim) => backfill(sim, 1));
  scenario(
    `a hot key`,
    (sim) => sim.scenario("not a call of the helper"),
  );
  scenario(`${"templated"}`, (sim) => sim);
});
"#;

    #[test]
    fn a_helpers_calls_are_counted_and_not_its_declaration_nor_another_values_member() {
        assert_eq!(calls(HELPER, "scenario"), Ok(3));
        assert_eq!(calls("function scenario(name) {}\nscenario('a')", "scenario"), Ok(1));
        let provided =
            "test.provider('a', f);\ntest('b');\nx.test.provider('c');\ntest.provider.skip('d')";
        assert_eq!(calls(provided, "test.provider"), Ok(1));
        assert_eq!(calls(provided, "test"), Ok(1));
    }

    #[test]
    fn a_helper_called_where_it_may_run_other_than_once_is_refused_at_its_line() {
        let why = "in a loop, a condition or a function, so how often it runs is not read";
        let misplaced = [
            "for (const n of [1, 2]) {\n  scenario('a');\n}",
            "for (const n of [1, 2])\n  scenario('a');",
            "if (wide) scenario('a');\nelse\n  scenario('b');",
            "const run = () => scenario('a');",
            "[1, 2].forEach(() => scenario('a'));",
            "function all() {\n  scenario('a');\n}",
        ];
        for text in misplaced {
            let found = calls(text, "scenario").expect_err(text);
            assert!(found.iter().all(|problem| problem.ends_with(why)), "{text}: {found:?}");
        }
        assert_eq!(
            calls("describe('d', () => {\n  scenario('a');\n});\nscenario('b')", "scenario"),
            Ok(2)
        );
    }

    #[test]
    fn the_plain_strings_are_read_and_a_template_with_a_substitution_is_not() {
        let strings = strings(HELPER);
        for plain in ["Domain backfill (simulated)", "one source, one key", "a hot key"] {
            assert!(strings.contains(plain), "{plain:?} is not read");
        }
        assert!(!strings.iter().any(|string| string.contains("templated")));
    }
}
