use super::step::{clipped_joined, joined};
use crate::block::StreamRef;
use crate::definition::DefinitionError;
use crate::dynamic::Fault;
use crate::model::ModelDef;
use crate::runtime::Inner;
use std::cmp::Ordering;
use std::fmt;

use super::{Dialect, Step};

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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

impl fmt::Display for StepKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.pad(self.as_str())
    }
}

/// Where a story's run left one step. See [the module's example](mod@crate::story#examples).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepStatus {
    /// The step ran, and what it expects held.
    Passed,
    /// The step ran, and failed the story.
    Failed,
    /// The story stopped before the step ran.
    NotRun,
}

/// A failed story expectation. Its `Display` starts with its
/// [`reason`](Self::reason), then lists every step (✓ passed, ✗ failed,
/// blank: not run) and the events each touched aggregate committed so far.
/// See [the module's example](mod@crate::story#examples).
#[derive(Clone)]
pub struct StoryFailure(Box<Failure>);

/// What a [`StoryFailure`] holds. Boxed: a failure travels up through every
/// step's `Result`, and most steps pass.
#[derive(Clone)]
struct Failure {
    failed: StepFailedInner,
    steps: Vec<StepReport>,
    shown: Shown,
    order: Vec<String>,
}

/// What a failure shows after its reason.
#[derive(Clone)]
enum Shown {
    /// Nothing: the run stopped at no step.
    Reason,
    /// The step list: a story's run on a driver, whose system is a black box.
    Steps,
    /// The step list, and the tags of the events each touched stream committed so far.
    StepsAndEvents(Vec<(StreamRef, Vec<String>)>),
}

impl StoryFailure {
    /// The step that failed (the last step for a failure at the end of the story).
    #[must_use]
    pub fn step(&self) -> usize {
        match self.0.failed.at {
            FailedAt::Run => 0,
            FailedAt::Step(step) => step,
            FailedAt::End => self.0.steps.len(),
        }
    }

    /// Why the story failed, and in which order of its concurrent work if
    /// only another one fails it, without the step list.
    #[must_use]
    pub fn reason(&self) -> String {
        match self.0.order.as_slice() {
            [] => self.0.failed.message.clone(),
            _ => format!("{}", fmt::from_fn(|f| self.write_reason(f))),
        }
    }

    fn write_reason(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.failed.message)?;
        if !self.0.order.is_empty() {
            write!(f, "\n  in another order of concurrent work: {}", joined(&self.0.order, "; "))?;
        }
        Ok(())
    }

    /// How far the story got with each step.
    #[must_use]
    pub fn steps(&self) -> &[StepReport] {
        &self.0.steps
    }

    /// The tags of the events committed so far, per touched stream.
    #[must_use]
    pub fn events(&self) -> &[(StreamRef, Vec<String>)] {
        match &self.0.shown {
            Shown::StepsAndEvents(events) => events,
            Shown::Reason | Shown::Steps => &[],
        }
    }

    /// When the story failed only in another order of its concurrent work:
    /// what ran earlier than it was queued. Empty otherwise.
    #[must_use]
    pub fn order(&self) -> &[String] {
        &self.0.order
    }
}

impl fmt::Debug for StoryFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoryFailure")
            .field("step", &self.step())
            .field("reason", &self.reason())
            .field("steps", &self.0.steps)
            .field("events", &self.events())
            .field("order", &self.0.order)
            .finish()
    }
}

impl fmt::Display for StoryFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Failure { failed, steps, shown, .. } = &*self.0;
        self.write_reason(f)?;
        match shown {
            Shown::Reason => Ok(()),
            Shown::Steps => {
                f.write_str("\n\n")?;
                write_steps(f, failed, steps)
            }
            Shown::StepsAndEvents(events) => {
                f.write_str("\n\n")?;
                write_report(f, failed, steps, events)
            }
        }
    }
}
impl std::error::Error for StoryFailure {}

impl StoryFailure {
    fn faulted(fault: &Fault) -> StoryFailure {
        StoryFailure::of_run(fault.halting().to_string())
    }

    fn refused(error: &DefinitionError) -> StoryFailure {
        StoryFailure::of_run(error.to_string())
    }

    pub(crate) fn of_run(message: String) -> StoryFailure {
        StoryFailure::failed(
            StepFailedInner { at: FailedAt::Run, message, compared: None, detail: None },
            Vec::new(),
            Shown::Reason,
        )
    }

    /// A failed step of a run with no events to show (a run on a driver,
    /// whose system is a black box): it ends with the step list alone.
    pub(crate) fn of_steps(
        failure: StepFailed,
        steps: &[Step],
        dialect: &dyn Dialect,
    ) -> StoryFailure {
        let failed = failure.into_inner();
        let reports = story_reports(failed.at, steps, dialect);
        StoryFailure::failed(failed, reports, Shown::Steps)
    }

    /// The same failure, which only this order of the story's concurrent
    /// work fails: what ran earlier than it was queued.
    pub(super) fn in_order(mut self, order: Vec<String>) -> StoryFailure {
        self.0.order = order;
        self
    }

    fn failed(failed: StepFailedInner, steps: Vec<StepReport>, shown: Shown) -> StoryFailure {
        StoryFailure(Box::new(Failure { failed, steps, shown, order: Vec::new() }))
    }
}

/// Why a run of a story stopped short: a step failed (in some order of its
/// concurrent work), or a host callback's fault halted it: the first
/// [`Fault`] of the run. Only a model defined at run
/// time has callbacks that fault.
#[derive(Debug)]
pub enum Halt {
    /// A step failed: the failure, with every step and what each touched aggregate committed.
    Failed(StoryFailure),
    /// A host callback of a model defined at run time faulted.
    Faulted(Fault),
    /// The model was refused as a run built its handlers: a projection a
    /// rewrite reaches does not follow its rewrites (upstream refuses the
    /// model's Layer so, and its story dies with the `DefinitionError`).
    Refused(DefinitionError),
}

/// As the story's failure reads: a fault says which host callback failed.
impl fmt::Display for Halt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Halt::Failed(failure) => fmt::Display::fmt(failure, f),
            Halt::Faulted(fault) => fmt::Display::fmt(&fault.halting(), f),
            Halt::Refused(error) => fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for Halt {}

impl Halt {
    /// The story's failure, as a typed story reports it: a fault, which no
    /// typed callback raises, says which host callback failed.
    pub(crate) fn failure(self) -> StoryFailure {
        match self {
            Halt::Failed(failure) => failure,
            Halt::Faulted(fault) => StoryFailure::faulted(&fault),
            Halt::Refused(error) => StoryFailure::refused(&error),
        }
    }
}

/// A failure inside the runner, before it is turned into a [`StoryFailure`].
/// Boxed: a failure travels up through every step's `Result`, and most steps pass.
#[derive(Clone)]
pub(crate) struct StepFailed(Box<StepFailedInner>);

#[derive(Clone)]
struct StepFailedInner {
    at: FailedAt,
    message: String,
    /// What the step expected and what it got, when it compares the two.
    compared: Option<Mismatch>,
    /// A line to print under the failed step.
    detail: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FailedAt {
    /// Before its first step: the story could not run.
    Run,
    /// At this step, from 1.
    Step(usize),
    /// After its last step: about the whole story.
    End,
}

impl FailedAt {
    fn status_of(self, step: usize) -> StepStatus {
        match self {
            FailedAt::Run => StepStatus::NotRun,
            FailedAt::End => StepStatus::Passed,
            FailedAt::Step(failed) => match step.cmp(&failed) {
                Ordering::Less => StepStatus::Passed,
                Ordering::Equal => StepStatus::Failed,
                Ordering::Greater => StepStatus::NotRun,
            },
        }
    }
}

#[derive(Clone)]
pub(crate) struct Compared {
    pub(crate) expected: String,
    pub(crate) actual: String,
}

/// What a failed step expected and what it got, and what the pair is about: `Counter/c-1`.
#[derive(Clone)]
struct Mismatch {
    about: Option<String>,
    expected: String,
    actual: String,
}

impl StepFailed {
    pub(crate) fn at_step(step: usize, message: impl Into<String>) -> Self {
        Self::new(FailedAt::Step(step), message.into())
    }

    pub(crate) fn at_end(message: impl Into<String>) -> Self {
        Self::new(FailedAt::End, message.into())
    }

    pub(crate) fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.0.detail = Some(detail.into());
        self
    }

    pub(crate) fn compared(self, expected: impl Into<String>, actual: impl Into<String>) -> Self {
        self.mismatch(None, expected.into(), actual.into())
    }

    pub(crate) fn compared_about(
        self,
        about: impl Into<String>,
        expected: impl Into<String>,
        actual: impl Into<String>,
    ) -> Self {
        self.mismatch(Some(about.into()), expected.into(), actual.into())
    }

    fn new(at: FailedAt, message: String) -> Self {
        Self(Box::new(StepFailedInner { at, message, compared: None, detail: None }))
    }

    fn mismatch(mut self, about: Option<String>, expected: String, actual: String) -> Self {
        self.0.compared = Some(Mismatch { about, expected, actual });
        self
    }

    fn into_inner(self) -> StepFailedInner {
        *self.0
    }
}

/// How a step fails: its number, and its kind before the message.
pub(crate) trait Fail: Fn(String) -> StepFailed + Copy {}
impl<F: Fn(String) -> StepFailed + Copy> Fail for F {}

pub(crate) fn failing(step: usize, kind: StepKind) -> impl Fail {
    move |message| StepFailed::at_step(step, format!("{kind}: {message}"))
}

pub(super) fn report(
    failure: StepFailed,
    steps: &[Step],
    model: &ModelDef,
    inner: &Inner,
    touched: &[StreamRef],
    dialect: &dyn Dialect,
) -> StoryFailure {
    let events: Vec<(StreamRef, Vec<String>)> = touched
        .iter()
        .map(|name| {
            (
                name.clone(),
                inner.stream(model, name).map_or_else(Vec::new, |data| {
                    data.events.iter().map(|recorded| recorded.event.tag().to_string()).collect()
                }),
            )
        })
        .collect();
    let failed = failure.into_inner();
    let reports = story_reports(failed.at, steps, dialect);
    StoryFailure::failed(failed, reports, Shown::StepsAndEvents(events))
}

/// How far a run got with each step: passed before the failed step, not run after it.
fn story_reports(at: FailedAt, steps: &[Step], dialect: &dyn Dialect) -> Vec<StepReport> {
    steps
        .iter()
        .enumerate()
        .map(|(index, step)| {
            let step_no = index + 1;
            StepReport {
                step: step_no,
                kind: step.kind(),
                status: at.status_of(step_no),
                summary: step.describe(dialect),
            }
        })
        .collect()
}

mod format;

use format::{write_report, write_steps};
