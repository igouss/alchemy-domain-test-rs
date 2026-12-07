//! What a prover says of a rule against a command, and the inputs it
//! says it on: a verdict, and a counterexample the real code confirmed.

use crate::story::ScriptStep;
use std::fmt;

/// A request context as a counterexample has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextValue {
    pub name: &'static str,
    /// The value, as `{:?}` shows it; `None` when it is absent.
    pub value: Option<String>,
}

impl fmt::Display for ContextValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.value {
            Some(value) => write!(f, "{} = {value}", self.name),
            None => write!(f, "{} absent", self.name),
        }
    }
}

/// Inputs and what the real code did with them, run concretely. Values are
/// as `{:?}` shows them: a report holds every aggregate's, of every type,
/// and is `Send + Sync`. The command itself is what the prover hands
/// `Verify` to send ([`Proven::counterexamples`](super::Proven::counterexamples)).
#[derive(Clone, Debug)]
pub struct Counterexample {
    pub state: String,
    pub command: String,
    pub context: Vec<ContextValue>,
    /// The time the command is handled at: `decide`'s `cx.now()`, and each
    /// event's `envelope.at()`.
    pub now: String,
    /// The id the command was sent under, `decide`'s `cx.command_id()`,
    /// as `Debug` writes it.
    pub command_id: String,
    /// Its instance's version before it: `decide`'s `cx.version()`.
    pub version: String,
    /// Empty where the code died before recording.
    pub events: String,
    pub after: String,
    /// The same, as the steps of a story, from that state: `Debug` forms,
    /// which a story may need written as Rust (`.into()` on a string, a
    /// `Timestamp` field's time in `Timestamp::parse(..)`).
    pub steps: Vec<ScriptStep>,
}

/// Inputs on which a command's handler (or `evolve`) dies: the real one, run concretely.
#[derive(Clone, Debug)]
pub struct Death {
    pub counterexample: Counterexample,
    /// What it panicked with.
    pub defect: String,
}

/// A line of the domain's code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Site {
    pub file: String,
    pub line: u32,
}

impl Site {
    /// Where a `#[track_caller]` function was called.
    #[must_use]
    pub fn of(at: &std::panic::Location<'_>) -> Site {
        Site {
            file: at.file().to_string(),
            line: at.line(),
        }
    }
}

impl std::fmt::Display for Site {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.file, self.line)
    }
}

/// How a rule stands against one command: upstream's `Verdict`.
#[derive(Clone, Debug)]
pub enum Verdict {
    /// No state the invariants allow and no input break it.
    Proved,
    /// The real code breaks it on these inputs.
    Violated(Box<Counterexample>),
    /// The solver found inputs, but the real code keeps the rule on them.
    Unconfirmed(String),
    /// The code did something with a symbolic value the prover does not
    /// follow: at the line of the domain's code that did it, when the value
    /// knows it (an operator does; formatting, reached through `core::fmt`,
    /// does not).
    NotTranslated { at: Option<Site>, reason: String },
    /// No list of up to a few items breaks it: longer lists were not looked at.
    Bounded(String),
    /// The prover gave up: too many paths, a path too long, or the solver could not decide.
    Unknown(String),
    /// The code took another path when run again on the same decisions: it is not deterministic.
    Misread(String),
}

impl Verdict {
    #[must_use]
    pub fn is_proved(&self) -> bool {
        matches!(self, Verdict::Proved)
    }

    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Verdict::Proved => "proved",
            Verdict::Violated(_) => "violated",
            Verdict::Unconfirmed(_) => "not confirmed",
            Verdict::NotTranslated { .. } => "not supported",
            Verdict::Bounded(_) => "proved for short lists only",
            Verdict::Unknown(_) => "not decided",
            Verdict::Misread(_) => "read wrongly",
        }
    }

    /// Why it is not proved, in a line: empty for `Proved`.
    #[must_use]
    pub fn reason(&self) -> String {
        match self {
            Verdict::Proved => String::new(),
            Verdict::Violated(c) => format!("{} breaks it from {}", c.command, c.state),
            Verdict::NotTranslated {
                at: Some(site),
                reason,
            } => format!("{reason} at {site}"),
            Verdict::NotTranslated { at: None, reason }
            | Verdict::Unconfirmed(reason)
            | Verdict::Bounded(reason)
            | Verdict::Unknown(reason)
            | Verdict::Misread(reason) => reason.clone(),
        }
    }
}
