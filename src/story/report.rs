use super::step::{clipped_joined, joined};
use crate::block::StreamRef;
use crate::definition::DefinitionError;
use crate::dynamic::Fault;
use crate::model::ModelDef;
use crate::runtime::Inner;
use std::borrow::Cow;
use std::cmp::Ordering;
use std::fmt;

use super::{Dialect, Step};

mod format;
mod step;

pub use step::{StepKind, StepReport, StepStatus};

use format::{write_report, write_steps};

/// A failed story expectation. Its `Display` starts with its
/// [`reason`](Self::reason), then lists every step (✓ passed, ✗ failed,
/// blank: not run) and the events each touched aggregate committed so far.
/// See [the module's example](mod@crate::story#examples).
#[derive(Clone)]
pub struct StoryFailure(Box<Failure>);

/// What a [`StoryFailure`] holds. Boxed: a failure travels up through every
/// step's `Result`, and most steps pass.
#[derive(Clone)]
enum Failure {
    /// Before the first step: the story could not run.
    Run { message: String },
    /// At a step, or at the end of the story after all steps ran.
    Steps {
        where_failed: FailedWhere,
        message: String,
        steps: Vec<StepReport>,
        events: Option<Vec<(StreamRef, Vec<String>)>>,
        order: Vec<String>,
    },
}

#[derive(Clone)]
enum FailedWhere {
    /// At this step, from 1.
    Step {
        step: usize,
        /// What the step expected and what it got, when it compares the two.
        compared: Option<Mismatch>,
        /// A line to print under the failed step.
        detail: Option<String>,
    },
    /// After its last step: about the whole story.
    End {
        /// Lines to print under the `end` marker.
        detail: Option<String>,
    },
}

impl FailedWhere {
    fn status_of(&self, step: usize) -> StepStatus {
        match self {
            FailedWhere::End { .. } => StepStatus::Passed,
            FailedWhere::Step { step: failed, .. } => match step.cmp(failed) {
                Ordering::Less => StepStatus::Passed,
                Ordering::Equal => StepStatus::Failed,
                Ordering::Greater => StepStatus::NotRun,
            },
        }
    }
}

impl StoryFailure {
    /// The step that failed, from 1; `None` when the failure was before the first step or at the
    /// end of the story.
    #[must_use]
    pub fn step(&self) -> Option<usize> {
        match &*self.0 {
            Failure::Steps { where_failed: FailedWhere::Step { step, .. }, .. } => Some(*step),
            Failure::Run { .. } | Failure::Steps { where_failed: FailedWhere::End { .. }, .. } => {
                None
            }
        }
    }

    /// Why the story failed, and in which order of its concurrent work if
    /// only another one fails it, without the step list.
    #[must_use]
    pub fn reason(&self) -> Cow<'_, str> {
        match &*self.0 {
            Failure::Run { message } => Cow::Borrowed(message),
            Failure::Steps { message, order, .. } if order.is_empty() => Cow::Borrowed(message),
            Failure::Steps { .. } => {
                Cow::Owned(format!("{}", fmt::from_fn(|f| self.write_reason(f))))
            }
        }
    }

    fn write_reason(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &*self.0 {
            Failure::Run { message } => f.write_str(message),
            Failure::Steps { message, order, .. } => {
                f.write_str(message)?;
                if !order.is_empty() {
                    write!(f, "\n  in another order of concurrent work: {}", joined(order, "; "))?;
                }
                Ok(())
            }
        }
    }

    /// How far the story got with each step.
    #[must_use]
    pub fn steps(&self) -> &[StepReport] {
        match &*self.0 {
            Failure::Run { .. } => &[],
            Failure::Steps { steps, .. } => steps,
        }
    }

    /// The tags of the events committed so far, per touched stream.
    #[must_use]
    pub fn events(&self) -> &[(StreamRef, Vec<String>)] {
        match &*self.0 {
            Failure::Steps { events: Some(events), .. } => events,
            Failure::Run { .. } | Failure::Steps { events: None, .. } => &[],
        }
    }

    /// When the story failed only in another order of its concurrent work:
    /// what ran earlier than it was queued. Empty otherwise.
    #[must_use]
    pub fn order(&self) -> &[String] {
        match &*self.0 {
            Failure::Run { .. } => &[],
            Failure::Steps { order, .. } => order,
        }
    }
}

impl fmt::Debug for StoryFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StoryFailure")
            .field("step", &self.step())
            .field("reason", &self.reason())
            .field("steps", &self.steps())
            .field("events", &self.events())
            .field("order", &self.order())
            .finish()
    }
}

impl fmt::Display for StoryFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.write_reason(f)?;
        match &*self.0 {
            Failure::Run { .. } => Ok(()),
            Failure::Steps { where_failed, steps, events: None, .. } => {
                f.write_str("\n\n")?;
                write_steps(f, where_failed, steps)
            }
            Failure::Steps { where_failed, steps, events: Some(events), .. } => {
                f.write_str("\n\n")?;
                write_report(f, where_failed, steps, events)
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
        StoryFailure(Box::new(Failure::Run { message }))
    }

    /// A failed step of a run with no events to show (a run on a driver,
    /// whose system is a black box): it ends with the step list alone.
    pub(crate) fn of_steps(
        failure: StepFailed,
        steps: &[Step],
        dialect: &dyn Dialect,
    ) -> StoryFailure {
        let StepFailedInner { where_failed, message } = failure.into_inner();
        let reports = story_reports(&where_failed, steps, dialect);
        StoryFailure(Box::new(Failure::Steps {
            where_failed,
            message,
            steps: reports,
            events: None,
            order: Vec::new(),
        }))
    }

    /// The same failure, which only this order of the story's concurrent
    /// work fails: what ran earlier than it was queued.
    pub(super) fn in_order(mut self, swaps: Vec<String>) -> StoryFailure {
        if let Failure::Steps { order, .. } = &mut *self.0 {
            *order = swaps;
        }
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

impl std::error::Error for Halt {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Halt::Failed(failure) => Some(failure),
            Halt::Faulted(fault) => Some(fault),
            Halt::Refused(error) => Some(error),
        }
    }
}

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
    where_failed: FailedWhere,
    message: String,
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
        Self::new(FailedWhere::Step { step, compared: None, detail: None }, message.into())
    }

    pub(crate) fn at_end(message: impl Into<String>) -> Self {
        Self::new(FailedWhere::End { detail: None }, message.into())
    }

    pub(crate) fn with_detail(mut self, detail: impl Into<String>) -> Self {
        let detail = Some(detail.into());
        match &mut self.0.where_failed {
            FailedWhere::Step { detail: slot, .. } | FailedWhere::End { detail: slot } => {
                *slot = detail;
            }
        }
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

    fn new(where_failed: FailedWhere, message: String) -> Self {
        Self(Box::new(StepFailedInner { where_failed, message }))
    }

    fn mismatch(mut self, about: Option<String>, expected: String, actual: String) -> Self {
        if let FailedWhere::Step { compared, .. } = &mut self.0.where_failed {
            *compared = Some(Mismatch { about, expected, actual });
        }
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
    let StepFailedInner { where_failed, message } = failure.into_inner();
    let reports = story_reports(&where_failed, steps, dialect);
    StoryFailure(Box::new(Failure::Steps {
        where_failed,
        message,
        steps: reports,
        events: Some(events),
        order: Vec::new(),
    }))
}

/// How far a run got with each step: passed before the failed step, not run after it.
fn story_reports(
    where_failed: &FailedWhere,
    steps: &[Step],
    dialect: &dyn Dialect,
) -> Vec<StepReport> {
    steps
        .iter()
        .enumerate()
        .map(|(index, step)| {
            let step_no = index + 1;
            StepReport {
                step: step_no,
                kind: step.kind(),
                status: where_failed.status_of(step_no),
                summary: step.describe(dialect),
            }
        })
        .collect()
}
