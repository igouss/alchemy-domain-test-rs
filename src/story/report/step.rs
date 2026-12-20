use std::fmt;

/// How far a story got with one step. See [the module's example](mod@crate::story#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct StepReport {
    /// The step's number, from 1.
    pub step: usize,
    /// What the step does.
    pub kind: StepKind,
    /// Whether it passed, failed, or was never reached.
    pub status: StepStatus,
    /// A one-line summary of the step.
    pub summary: String,
}

/// What a step of a story does.
/// See [the module's example](mod@crate::story#examples).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum StepKind {
    /// History committed on a stream before the story acts (`given`).
    Given,
    /// A command sent, and what it caused run until the model settles (`when`).
    When,
    /// The next events committed on a stream (`then`).
    Then,
    /// The last command, query or read was refused with a rejection (`rejected`).
    Rejected,
    /// The last command was accepted with a reply (`replied`).
    Replied,
    /// An aggregate instance's state (`state`).
    State,
    /// A view key's state, as the model holds it (`view`).
    View,
    /// Every event a view key emitted (`emitted`).
    Emitted,
    /// The next entries appended to a stream key (`streamed`).
    Streamed,
    /// A query asked, and its answer (`query`).
    Query,
    /// A view or stream key read as a client does, through its validator (`read`, `peek`).
    Read,
    /// A call made to an external operation (`call`).
    Call,
    /// A stubbed operation's waiting call answered (`succeed`, `fail`, `die`).
    Answer,
    /// How a real call to an operation not stubbed ended (`returned`, `failed`, `died`).
    Returned,
    /// The clock moved to a time (`clock`).
    Clock,
    /// The clock moved forward by a duration (`advance`).
    Advance,
    /// A subject's key shredded in the story's vault (`shred`).
    Shred,
    /// A saga run started from outside the model (`start`).
    Start,
    /// A signal a saga run waits on, completed (`signal`).
    Signal,
    /// Where a saga run is (`saga`).
    Saga,
    /// A rewrite run on one instance (`rewrite`).
    Rewrite,
    /// A compaction run on one instance (`compact`).
    Compact,
    /// A service provided to every command and query after it (`provide`, `provide_with`).
    Provide,
    /// A value the run's handlers share, such as a projection's store (`resource`).
    Resource,
    /// A named check of what the system holds, read through its queries (`holds`), or a rule of
    /// the model (`holds_rule`).
    Holds,
}

impl StepKind {
    /// Its name, as a failure prints it: `Given`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            StepKind::Given => "Given",
            StepKind::When => "When",
            StepKind::Then => "Then",
            StepKind::Rejected => "Rejected",
            StepKind::Replied => "Replied",
            StepKind::State => "State",
            StepKind::View => "View",
            StepKind::Emitted => "Emitted",
            StepKind::Streamed => "Streamed",
            StepKind::Query => "Query",
            StepKind::Read => "Read",
            StepKind::Call => "Call",
            StepKind::Answer => "Answer",
            StepKind::Returned => "Returned",
            StepKind::Clock => "Clock",
            StepKind::Advance => "Advance",
            StepKind::Shred => "Shred",
            StepKind::Start => "Start",
            StepKind::Signal => "Signal",
            StepKind::Saga => "Saga",
            StepKind::Rewrite => "Rewrite",
            StepKind::Compact => "Compact",
            StepKind::Provide => "Provide",
            StepKind::Resource => "Resource",
            StepKind::Holds => "Holds",
        }
    }
}

impl AsRef<str> for StepKind {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl fmt::Display for StepKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.as_str())
    }
}

/// Where a story's run left one step. See [the module's example](mod@crate::story#examples).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StepStatus {
    /// The step ran, and what it expects held.
    Passed,
    /// The step ran, and failed the story.
    Failed,
    /// The story stopped before the step ran.
    NotRun,
}
