use super::step::{clipped_joined, joined};
use crate::block::StreamRef;
use crate::definition::DefinitionError;
use crate::dynamic::Fault;
use crate::model::ModelDef;
use crate::runtime::Inner;
use std::fmt;
use std::fmt::Debug;

use super::{Dialect, Step};

/// How far a story got with one step. See [the module's example](mod@crate::story#examples).
#[derive(Clone, Debug, PartialEq)]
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
    pub fn as_str(self) -> &'static str {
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
    failed: StepFailed,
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
                write_steps(f, failed, steps)?;
                Ok(())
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
            StepFailed { message, ..StepFailed::default() },
            Vec::new(),
            Shown::Reason,
        )
    }

    /// The same failure, which only this order of the story's concurrent
    /// work fails: what ran earlier than it was queued.
    pub(super) fn in_order(mut self, order: Vec<String>) -> StoryFailure {
        self.0.order = order;
        self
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
#[derive(Clone, Default)]
pub(crate) struct StepFailed {
    pub(crate) at: FailedAt,
    pub(crate) message: String,
    /// What the step expected and what it got, when it compares the two.
    /// Boxed: most failures have none, and the runner passes a failure up
    /// through every step's `Result`.
    pub(crate) compared: Option<Box<Mismatch>>,
    /// A line to print under the failed step.
    pub(crate) detail: Option<String>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum FailedAt {
    /// Before its first step: the story could not run.
    #[default]
    Run,
    /// At this step, from 1.
    Step(usize),
    /// After its last step: about the whole story.
    End,
}

#[derive(Clone)]
pub(crate) struct Compared {
    pub(crate) expected: String,
    pub(crate) actual: String,
}

/// What a failed step expected and what it got, and what the pair is about: `Counter/c-1`.
#[derive(Clone)]
pub(crate) struct Mismatch {
    about: Option<String>,
    expected: String,
    actual: String,
}

impl StepFailed {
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

    fn mismatch(mut self, about: Option<String>, expected: String, actual: String) -> Self {
        self.compared = Some(Box::new(Mismatch { about, expected, actual }));
        self
    }
}

/// How a step fails: its number, and its kind before the message.
pub(crate) trait Fail: Fn(String) -> StepFailed + Copy {}
impl<F: Fn(String) -> StepFailed + Copy> Fail for F {}

pub(crate) fn failing(step: usize, kind: StepKind) -> impl Fail {
    move |message| StepFailed {
        at: FailedAt::Step(step),
        message: format!("{kind}: {message}"),
        ..Default::default()
    }
}

/// How far a run got with each step, each given by its kind and its
/// one-line summary: passed before the failed step, not run after it.
pub(crate) fn step_reports(
    failure: &StepFailed,
    steps: impl IntoIterator<Item = (StepKind, String)>,
) -> Vec<StepReport> {
    steps
        .into_iter()
        .enumerate()
        .map(|(index, (kind, summary))| StepReport {
            step: index + 1,
            kind,
            status: match failure.at {
                FailedAt::Step(failed) if index + 1 < failed => StepStatus::Passed,
                FailedAt::Step(failed) if index + 1 == failed => StepStatus::Failed,
                FailedAt::End => StepStatus::Passed,
                FailedAt::Run | FailedAt::Step(_) => StepStatus::NotRun,
            },
            summary,
        })
        .collect()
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
    let reports = story_reports(&failure, steps, dialect);
    StoryFailure::failed(failure, reports, Shown::StepsAndEvents(events))
}

pub(super) fn story_reports(
    failure: &StepFailed,
    steps: &[Step],
    dialect: &dyn Dialect,
) -> Vec<StepReport> {
    step_reports(failure, steps.iter().map(|step| (step.kind(), step.describe(dialect))))
}

impl StoryFailure {
    /// A failed step of a run with no events to show (a run on a driver,
    /// whose system is a black box): it ends with the step list alone.
    pub(crate) fn of_steps(failure: StepFailed, steps: Vec<StepReport>) -> StoryFailure {
        StoryFailure::failed(failure, steps, Shown::Steps)
    }

    fn failed(failed: StepFailed, steps: Vec<StepReport>, shown: Shown) -> StoryFailure {
        StoryFailure(Box::new(Failure { failed, steps, shown, order: Vec::new() }))
    }
}

fn digits(mut n: usize) -> usize {
    let mut width = 1;
    while n >= 10 {
        n /= 10;
        width += 1;
    }
    width
}

fn write_report(
    f: &mut fmt::Formatter<'_>,
    failure: &StepFailed,
    steps: &[StepReport],
    events: &[(StreamRef, Vec<String>)],
) -> fmt::Result {
    if write_steps(f, failure, steps)? {
        f.write_str("\n")?;
    }
    f.write_str("  events so far")?;
    if events.is_empty() {
        f.write_str("\n    nothing")?;
    }
    for (stream, tags) in events {
        if tags.is_empty() {
            write!(f, "\n    {stream}: nothing")?;
        } else {
            write!(f, "\n    {stream}: {}", clipped_joined(tags, " → ", 120))?;
        }
    }
    Ok(())
}

fn write_steps(
    f: &mut fmt::Formatter<'_>,
    failure: &StepFailed,
    steps: &[StepReport],
) -> Result<bool, fmt::Error> {
    let width = digits(steps.len());
    let mut wrote = false;
    for s in steps {
        let mark = match s.status {
            StepStatus::Passed => "✓",
            StepStatus::Failed => "✗",
            StepStatus::NotRun => " ",
        };
        let head_w = 6 + width + s.kind.as_str().len().max(10);
        if wrote {
            f.write_str("\n")?;
        }
        wrote = true;
        if s.status == StepStatus::Failed
            && let Some(Mismatch { about, expected, actual }) = failure.compared.as_deref()
        {
            // `Ref: expected X` / `     got      Y`, with the ref (if any) kept in front.
            let label_w = about.as_ref().map_or(0, |a| a.chars().count() + 2);
            write!(f, "  {mark} {:>width$} {:<10} ", s.step, s.kind)?;
            if let Some(about) = about {
                write!(f, "{about}: ")?;
            }
            write!(f, "expected {expected}\n{:head_w$}{:label_w$}got      {actual}", "", "")?;
        } else if s.summary.trim_end().is_empty() {
            write!(f, "  {mark} {:>width$} {}", s.step, s.kind)?;
        } else {
            write!(f, "  {mark} {:>width$} {:<10} {}", s.step, s.kind, s.summary.trim_end())?;
        }
        if s.status == StepStatus::Failed
            && let Some(detail) = &failure.detail
        {
            write!(f, "\n{:head_w$}{detail}", "")?;
        }
    }
    if failure.at == FailedAt::End {
        let head_w = 16 + width;
        let mut detail = failure.detail.as_deref().unwrap_or("").lines();
        if wrote {
            f.write_str("\n")?;
        }
        wrote = true;
        match detail.next() {
            Some(first) => write!(f, "  ✗ {:width$} {:<10} {first}", "", "end")?,
            None => write!(f, "  ✗ {:width$} end", "")?,
        }
        for line in detail {
            write!(f, "\n{:head_w$}{line}", "")?;
        }
    }
    Ok(wrote)
}
