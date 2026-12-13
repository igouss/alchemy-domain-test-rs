//! The lexer of the `comments` check: each line's comment, and what is open where it starts,
//! with strings, raw strings and character literals told apart from code.

/// How a comment that starts on a line begins.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Comment {
    Plain,
    /// `///`, the line's first token.
    Outer,
    /// `//!`, the line's first token.
    Inner,
}

/// A line, as the lexer leaves it.
pub(crate) struct Line<'a> {
    pub(crate) text: &'a str,
    pub(crate) comment: Option<Comment>,
    /// The line of the innermost `{` open where it starts.
    pub(crate) opener: Option<usize>,
    /// How many `(` and `[` are open where it starts.
    pub(crate) nesting: usize,
}

/// Each line of `text`, and the line (from 1) each block comment starts on.
pub(crate) fn scan(text: &str) -> (Vec<Line<'_>>, Vec<usize>) {
    let lines = text
        .lines()
        .map(|text| Line { text: text.trim(), comment: None, opener: None, nesting: 0 })
        .collect();
    let mut lexer = Lexer {
        chars: text.chars().collect(),
        at: 0,
        lines,
        line: 0,
        code: false,
        braces: Vec::new(),
        nesting: 0,
        blocks: Vec::new(),
    };
    while lexer.at < lexer.chars.len() {
        lexer.token();
    }
    (lexer.lines, lexer.blocks)
}

struct Lexer<'a> {
    chars: Vec<char>,
    at: usize,
    lines: Vec<Line<'a>>,
    line: usize,
    /// Code came before, on this line.
    code: bool,
    /// The line of each `{` open.
    braces: Vec<usize>,
    nesting: usize,
    blocks: Vec<usize>,
}

impl Lexer<'_> {
    fn peek(&self, ahead: usize) -> char {
        self.chars.get(self.at + ahead).copied().unwrap_or('\0')
    }

    /// Past a newline, the next line starts with what is open here.
    fn bump(&mut self) {
        if self.peek(0) == '\n' {
            self.line += 1;
            self.code = false;
            if let Some(next) = self.lines.get_mut(self.line) {
                next.opener = self.braces.last().copied();
                next.nesting = self.nesting;
            }
        }
        self.at += 1;
    }

    fn bump_by(&mut self, n: usize) {
        for _ in 0..n {
            self.bump();
        }
    }

    /// A comment, a literal, or one character of code.
    fn token(&mut self) {
        match self.peek(0) {
            '/' if self.peek(1) == '/' => self.line_comment(),
            '/' if self.peek(1) == '*' => self.block_comment(),
            '"' => self.string(),
            'r' | 'b' | 'c' if self.raw_string() => {}
            '\'' => self.quote(),
            c => {
                match c {
                    '{' => self.braces.push(self.line),
                    '}' => {
                        self.braces.pop();
                    }
                    '(' | '[' => self.nesting += 1,
                    ')' | ']' => self.nesting = self.nesting.saturating_sub(1),
                    _ => {}
                }
                self.code |= !c.is_whitespace();
                self.bump();
            }
        }
    }

    fn line_comment(&mut self) {
        let start: String = (0..4).map(|ahead| self.peek(ahead)).collect();
        let kind = if self.code {
            Comment::Plain
        } else if start.starts_with("///") && !start.starts_with("////") {
            Comment::Outer
        } else if start.starts_with("//!") {
            Comment::Inner
        } else {
            Comment::Plain
        };
        if let Some(line) = self.lines.get_mut(self.line) {
            line.comment = Some(kind);
        }
        while self.at < self.chars.len() && self.peek(0) != '\n' {
            self.at += 1;
        }
    }

    fn block_comment(&mut self) {
        self.blocks.push(self.line + 1);
        let mut depth = 0_usize;
        while self.at < self.chars.len() {
            if self.peek(0) == '/' && self.peek(1) == '*' {
                depth += 1;
                self.bump_by(2);
            } else if self.peek(0) == '*' && self.peek(1) == '/' {
                depth -= 1;
                self.bump_by(2);
                if depth == 0 {
                    return;
                }
            } else {
                self.bump();
            }
        }
    }

    fn string(&mut self) {
        self.bump();
        while self.at < self.chars.len() {
            match self.peek(0) {
                '\\' => self.bump_by(2),
                '"' => {
                    self.bump();
                    break;
                }
                _ => self.bump(),
            }
        }
        self.code = true;
    }

    /// Reads a raw string (`r"..."`, `br#"..."#`, `cr".."`) if one starts here.
    fn raw_string(&mut self) -> bool {
        let before = self.at.checked_sub(1).and_then(|at| self.chars.get(at));
        if before.is_some_and(|c| c.is_alphanumeric() || *c == '_') {
            return false;
        }
        let r = usize::from(self.peek(0) != 'r');
        let hashes = self.chars.iter().skip(self.at + r + 1).take_while(|c| **c == '#').count();
        if self.peek(r) != 'r' || self.peek(r + 1 + hashes) != '"' {
            return false;
        }
        self.bump_by(r + hashes + 2);
        while self.at < self.chars.len() {
            if self.peek(0) == '"' && (1..=hashes).all(|ahead| self.peek(ahead) == '#') {
                self.bump_by(hashes + 1);
                break;
            }
            self.bump();
        }
        self.code = true;
        true
    }

    /// A character literal, or the quote of a lifetime.
    fn quote(&mut self) {
        if self.peek(1) == '\\' {
            self.bump_by(3);
            while self.at < self.chars.len() && self.peek(0) != '\'' {
                self.bump();
            }
            self.bump();
        } else if self.peek(2) == '\'' {
            self.bump_by(3);
        } else {
            self.bump();
        }
        self.code = true;
    }
}
