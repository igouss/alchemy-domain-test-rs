//! What a prover says of a rule against a command, and the inputs it
//! says it on: a verdict, and a counterexample the real code confirmed.

use crate::story::ScriptStep;
use std::fmt;

/// A request context the command of a counterexample declares, as it was sent with it.
/// See [`Prove`'s example](crate::prove::Prove#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ContextValue {
    /// The request context's name: `CurrentActor`.
    pub name: String,
    /// The value, as a printed story writes it ([`Message::fmt_code`](crate::Message::fmt_code)).
    pub value: String,
}

impl fmt::Display for ContextValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} = {}", self.name, self.value)
    }
}

/// Inputs and what the real code did with them, run concretely. Values are
/// as a printed story writes them ([`Message::fmt_code`](crate::Message::fmt_code)):
/// a report holds every aggregate's, of every type,
/// and is `Send + Sync`. The command itself is what the prover hands
/// `Verify` to send. See [`Prove`'s example](crate::prove::Prove#examples).
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Counterexample {
    /// The state before the command.
    pub state: String,
    /// The command.
    pub command: String,
    /// Each request context the command declares, with the value it was sent with.
    pub context: Vec<ContextValue>,
    /// The time the command is handled at: `decide`'s `cx.now()`, and each
    /// event's `envelope.at()`.
    pub now: String,
    /// The id the command was sent under, `decide`'s `cx.command_id()`.
    pub command_id: String,
    /// Its instance's version before it: `decide`'s `cx.version()`.
    pub version: String,
    /// Empty where the code died before recording.
    pub events: String,
    /// The state after the events.
    pub after: String,
    /// The same, as the steps of a story, from that state, which paste into
    /// a `#[story]` (see [`ScriptStep`]).
    pub steps: Vec<ScriptStep>,
}

/// Inputs on which a command's handler (or `evolve`) dies: the real one, run concretely.
/// See [`Prove`'s example](crate::prove::Prove#examples).
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct Death {
    /// The inputs it dies on, and what the code did with them.
    pub counterexample: Counterexample,
    /// What it panicked with.
    pub defect: String,
}

/// A line of the domain's code. See [`Prove`'s example](crate::prove::Prove#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Site {
    /// The source file, as `Location::file` gives it.
    pub file: String,
    /// The line in it, from 1.
    pub line: u32,
}

impl Site {
    /// Where a `#[track_caller]` function was called.
    #[must_use]
    pub fn of(at: &std::panic::Location<'_>) -> Site {
        Site { file: at.file().to_string(), line: at.line() }
    }
}

impl std::fmt::Display for Site {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.file, self.line)
    }
}

/// How a rule stands against one command: upstream's `Verdict`.
/// See [`Prove`'s example](crate::prove::Prove#examples).
#[derive(Clone, Debug)]
pub enum Verdict {
    /// No state the invariants allow and no input break it.
    Proved,
    /// The real code breaks it on these inputs.
    Violated(Box<Counterexample>),
    /// The solver found inputs, but the real code keeps the rule on them.
    Unconfirmed(String),
    /// The code did something with a symbolic value the prover does not
    /// follow.
    NotTranslated {
        /// The line of the domain's code that did it, when the value knows it:
        /// an operator does; formatting, reached through `core::fmt`, does not.
        at: Option<Site>,
        /// What it did, which the prover does not follow.
        reason: String,
    },
    /// No list of up to a few items breaks it: longer lists were not looked at.
    Bounded(String),
    /// The prover gave up: too many paths, a path too long, or the solver could not decide.
    Unknown(String),
    /// The code took another path when run again on the same decisions: it is not deterministic.
    Misread(String),
}

impl Verdict {
    /// Whether it is [`Verdict::Proved`].
    #[must_use]
    pub fn is_proved(&self) -> bool {
        matches!(self, Verdict::Proved)
    }

    /// How a report labels it.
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
            Verdict::NotTranslated { at: Some(site), reason } => format!("{reason} at {site}"),
            Verdict::NotTranslated { at: None, reason }
            | Verdict::Unconfirmed(reason)
            | Verdict::Bounded(reason)
            | Verdict::Unknown(reason)
            | Verdict::Misread(reason) => reason.clone(),
        }
    }
}
