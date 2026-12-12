//! The tokens of a TypeScript test file, as the reader of its cases needs them: names, plain
//! strings, templates, punctuation, and the rest as values the cases do not depend on.

/// A token of the text, at its line.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Token {
    Ident(String),
    /// A string, or a template with no `${}`, its escapes read; `None` when one is not read.
    Text(Option<String>),
    /// A template with `${}` in it.
    Template,
    Punct(char),
    /// A number or a regular expression: a value the cases do not depend on.
    Other,
}

/// The tokens of `text`, each at its line, comments left out.
pub(super) fn tokens(text: &str) -> Vec<(usize, Token)> {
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
