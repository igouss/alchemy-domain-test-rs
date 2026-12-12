//! The test cases of an upstream TypeScript test file, read from its text: each `it`, `test`,
//! `describe` or `layer(..)` call at the top level or directly in a describe's callback, named as
//! vitest names it, its describes' titles and its own joined by spaces. What it cannot read exactly (a
//! title that is not a plain string, `.each`, a test call in a loop, a condition or a
//! function, tests an imported file declares) is a problem at its line: it never guesses.

use std::collections::BTreeSet;

/// A token of the text, at its line.
#[derive(Clone, Debug, PartialEq)]
enum Token {
    Ident(String),
    /// A string, or a template with no `${}`, its escapes read; `None` when one is not read.
    Text(Option<String>),
    /// A template with `${}` in it.
    Template,
    Punct(char),
    /// A number or a regular expression: a value the cases do not depend on.
    Other,
}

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
    let tokens = tokens(text);
    let mut read = Read { cases: Vec::new(), problems: Vec::new(), imports: Vec::new() };
    let mut open: Vec<Open> = Vec::new();
    let mut at = 0;
    while let Some((line, token)) = tokens.get(at) {
        let after_dot = at > 0 && tokens[at - 1].1 == Token::Punct('.');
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
    read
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
/// declaration.
pub(crate) fn calls(text: &str, name: &str) -> usize {
    let tokens = tokens(text);
    let parts: Vec<&str> = name.split('.').collect();
    let call: Vec<Token> = (parts.iter().enumerate())
        .flat_map(|(at, part)| {
            let after = if at + 1 == parts.len() { '(' } else { '.' };
            [Token::Ident((*part).to_string()), Token::Punct(after)]
        })
        .collect();
    let called = |at: &usize| {
        let before = at.checked_sub(1).map(|before| &tokens[before].1);
        let window = tokens.get(*at..*at + call.len()).map(|window| window.iter().map(|(_, t)| t));
        window.is_some_and(|window| window.eq(call.iter()))
            && !matches!(before, Some(Token::Punct('.')))
            && !matches!(before, Some(Token::Ident(word)) if word == "function")
    };
    (0..tokens.len()).filter(called).count()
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
    if !open.last().is_none_or(|open| matches!(open, Open::Body)) {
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

/// The tokens of `text`, each at its line, comments left out.
fn tokens(text: &str) -> Vec<(usize, Token)> {
    let chars: Vec<char> = text.chars().collect();
    let mut tokens: Vec<(usize, Token)> = Vec::new();
    let (mut at, mut line) = (0, 1);
    while let Some(&c) = chars.get(at) {
        let next = chars.get(at + 1).copied();
        let start = line;
        if c == '\n' {
            line += 1;
            at += 1;
        } else if c.is_whitespace() {
            at += 1;
        } else if c == '/' && next == Some('/') {
            while chars.get(at).is_some_and(|c| *c != '\n') {
                at += 1;
            }
        } else if c == '/' && next == Some('*') {
            at += 2;
            while at < chars.len() && !(chars[at] == '*' && chars.get(at + 1) == Some(&'/')) {
                line += usize::from(chars[at] == '\n');
                at += 1;
            }
            at += 2;
        } else if c == '"' || c == '\'' {
            let (text, end) = quoted(&chars, at + 1, c);
            at = end;
            tokens.push((start, Token::Text(text)));
        } else if c == '`' {
            let (token, end) = template(&chars, at + 1, &mut line);
            at = end;
            tokens.push((start, token));
        } else if c.is_alphabetic() || c == '_' || c == '$' {
            let end = (at..chars.len())
                .find(|&i| !(chars[i].is_alphanumeric() || chars[i] == '_' || chars[i] == '$'))
                .unwrap_or(chars.len());
            tokens.push((start, Token::Ident(chars[at..end].iter().collect())));
            at = end;
        } else if c.is_ascii_digit() {
            while chars.get(at).is_some_and(|c| c.is_alphanumeric() || *c == '.' || *c == '_') {
                at += 1;
            }
            tokens.push((start, Token::Other));
        } else if c == '/' && regex_may_start(tokens.last().map(|(_, token)| token)) {
            at = past_regex(&chars, at + 1);
            tokens.push((start, Token::Other));
        } else {
            tokens.push((start, Token::Punct(c)));
            at += 1;
        }
    }
    tokens
}

/// A string's text from `at` to its closing `quote`, and the place after it: `None` for one with
/// an escape other than `\\`, `\'`, `\"`, `\n` and `\t`.
fn quoted(chars: &[char], mut at: usize, quote: char) -> (Option<String>, usize) {
    let mut text = Some(String::new());
    while let Some(&c) = chars.get(at) {
        if c == quote || c == '\n' {
            return (text, at + 1);
        }
        if c == '\\' {
            let escaped = match chars.get(at + 1) {
                Some(&e @ ('\\' | '\'' | '"' | '`')) => Some(e),
                Some('n') => Some('\n'),
                Some('t') => Some('\t'),
                _ => None,
            };
            text = text.zip(escaped).map(|(mut text, e)| {
                text.push(e);
                text
            });
            at += 2;
            continue;
        }
        if let Some(text) = text.as_mut() {
            text.push(c);
        }
        at += 1;
    }
    (text, at)
}

/// A template from `at` to its closing backtick: its text when it holds no `${}`.
fn template(chars: &[char], mut at: usize, line: &mut usize) -> (Token, usize) {
    let mut text = String::new();
    let mut plain = true;
    while let Some(&c) = chars.get(at) {
        match c {
            '`' => break,
            '\\' => {
                text.extend(chars.get(at + 1));
                at += 2;
                continue;
            }
            '$' if chars.get(at + 1) == Some(&'{') => {
                plain = false;
                let mut depth = 0_usize;
                while let Some(&c) = chars.get(at) {
                    *line += usize::from(c == '\n');
                    depth = match c {
                        '{' => depth + 1,
                        '}' => depth - 1,
                        _ => depth,
                    };
                    at += 1;
                    if depth == 0 && c == '}' {
                        break;
                    }
                }
                continue;
            }
            _ => {
                *line += usize::from(c == '\n');
                text.push(c);
            }
        }
        at += 1;
    }
    let token = if plain { Token::Text(Some(text)) } else { Token::Template };
    (token, at + 1)
}

/// Whether a `/` after `last` starts a regular expression rather than dividing.
fn regex_may_start(last: Option<&Token>) -> bool {
    match last {
        None => true,
        Some(Token::Punct(c)) => !matches!(c, ')' | ']' | '}'),
        Some(Token::Ident(word)) => {
            matches!(word.as_str(), "return" | "typeof" | "case" | "in" | "of" | "yield" | "await")
        }
        Some(_) => false,
    }
}

fn past_regex(chars: &[char], mut at: usize) -> usize {
    let mut class = false;
    while let Some(&c) = chars.get(at) {
        match c {
            '\\' => at += 1,
            '[' => class = true,
            ']' => class = false,
            '/' if !class => break,
            '\n' => return at,
            _ => {}
        }
        at += 1;
    }
    at += 1;
    while chars.get(at).is_some_and(char::is_ascii_alphabetic) {
        at += 1;
    }
    at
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
        assert_eq!(calls(HELPER, "scenario"), 3);
        assert_eq!(calls("function scenario(name) {}\nscenario('a')", "scenario"), 1);
        let provided =
            "test.provider('a', f);\ntest('b');\nx.test.provider('c');\ntest.provider.skip('d')";
        assert_eq!(calls(provided, "test.provider"), 1);
        assert_eq!(calls(provided, "test"), 1);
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
