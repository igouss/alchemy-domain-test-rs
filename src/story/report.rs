use super::step::clip;
use crate::definition::DefinitionError;
use crate::dynamic::{Fault, StreamRef};
use crate::model::ModelDef;
use crate::runtime::Inner;
use std::fmt;
use std::fmt::Debug;

use super::{Dialect, Step};

/// How far a story got with one step.
#[derive(Clone, Debug, PartialEq)]
pub struct StepReport {
    /// The step's number, from 1.
    pub step: usize,
    /// The step's kind: `Given`, `When`, `Then`, ...
    pub kind: &'static str,
    pub status: StepStatus,
    /// A one-line summary of the step.
    pub summary: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepStatus {
    Passed,
    Failed,
    NotRun,
}

/// A failed story expectation. Its [`message`](Self::message) (and its
/// `Display`) starts with its [`reason`](Self::reason), then lists every step
/// (✓ passed, ✗ failed, blank: not run) and the events each touched aggregate
/// committed so far.
#[derive(Clone)]
pub struct StoryFailure(pub(super) Box<Failure>);

/// What a [`StoryFailure`] holds. Boxed: a failure travels up through every
/// step's `Result`, and most steps pass.
#[derive(Clone)]
pub(super) struct Failure {
    pub(super) step: usize,
    pub(super) message: String,
    pub(super) reason: String,
    pub(super) steps: Vec<StepReport>,
    pub(super) events: Vec<(String, Vec<String>)>,
    pub(super) order: Vec<String>,
}

impl StoryFailure {
    /// The step that failed (the last step for a failure at the end of the story).
    #[must_use]
    pub fn step(&self) -> usize {
        self.0.step
    }

    /// The whole failure: the reason, the step list and the events so far.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.0.message
    }

    /// Why the story failed, without the step list.
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.0.reason
    }

    /// How far the story got with each step.
    #[must_use]
    pub fn steps(&self) -> &[StepReport] {
        &self.0.steps
    }

    /// The tags of the events committed so far, per touched aggregate (`Aggregate/id`).
    #[must_use]
    pub fn events(&self) -> &[(String, Vec<String>)] {
        &self.0.events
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
            .field("step", &self.0.step)
            .field("message", &self.0.message)
            .field("reason", &self.0.reason)
            .field("steps", &self.0.steps)
            .field("events", &self.0.events)
            .field("order", &self.0.order)
            .finish()
    }
}

impl fmt::Display for StoryFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.message)
    }
}
impl std::error::Error for StoryFailure {}

impl StoryFailure {
    /// A story whose run a host callback's fault halted.
    fn faulted(fault: &Fault) -> StoryFailure {
        StoryFailure::of_run(fault.halting().to_string())
    }

    /// A story whose model a run refused as it built its handlers.
    fn refused(error: &DefinitionError) -> StoryFailure {
        StoryFailure::of_run(error.to_string())
    }

    /// A story (or a spec) that stopped for `message`, at no step.
    pub(crate) fn of_run(message: String) -> StoryFailure {
        StoryFailure(Box::new(Failure {
            step: 0,
            reason: message.clone(),
            message,
            steps: Vec::new(),
            events: Vec::new(),
            order: Vec::new(),
        }))
    }
}

/// Why a run of a story stopped short: a step failed (in some order of its
/// concurrent work), or a host callback's fault halted it: the first
/// [`Fault`] of the run. Only a model defined at run
/// time has callbacks that fault.
#[derive(Debug)]
pub enum Halt {
    Failed(StoryFailure),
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
#[derive(Default)]
pub(crate) struct StepFailed {
    pub(crate) step: usize,
    pub(crate) message: String,
    /// The failure is about the whole story, not one step.
    pub(crate) at_end: bool,
    /// What the step expected and what it got, when it compares the two.
    /// Boxed: most failures have none, and the runner passes a failure up
    /// through every step's `Result`.
    pub(crate) compared: Option<Box<Compared>>,
    /// What the expected / actual pair is about, e.g. `Counter/c-1`.
    pub(crate) label: Option<String>,
    /// A line to print under the failed step.
    pub(crate) detail: Option<String>,
}

/// What a failed step expected, and what it got.
pub(crate) struct Compared {
    pub(crate) expected: String,
    pub(crate) actual: String,
}

impl StepFailed {
    pub(crate) fn compared(
        mut self,
        expected: impl Into<String>,
        actual: impl Into<String>,
    ) -> Self {
        self.compared = Some(Box::new(Compared {
            expected: expected.into(),
            actual: actual.into(),
        }));
        self
    }
    pub(crate) fn labelled(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
}

/// How a step fails: its number, and its kind before the message.
pub(crate) trait Fail: Fn(String) -> StepFailed + Copy {}
impl<F: Fn(String) -> StepFailed + Copy> Fail for F {}

/// How step `step`, a step of this kind, fails.
pub(crate) fn failing(step: usize, kind: &'static str) -> impl Fail {
    move |message| StepFailed {
        step,
        message: format!("{kind}: {message}"),
        ..Default::default()
    }
}

/// How far a run got with each step, each given by its kind and its
/// one-line summary: passed before the failed step, not run after it.
pub(crate) fn step_reports(
    failure: &StepFailed,
    steps: impl IntoIterator<Item = (&'static str, String)>,
) -> Vec<StepReport> {
    steps
        .into_iter()
        .enumerate()
        .map(|(index, (kind, summary))| StepReport {
            step: index + 1,
            kind,
            status: if index + 1 < failure.step || (failure.at_end && index + 1 == failure.step) {
                StepStatus::Passed
            } else if index + 1 == failure.step {
                StepStatus::Failed
            } else {
                StepStatus::NotRun
            },
            summary,
        })
        .collect()
}

/// Turn a failed step into a failure that shows the whole story.
pub(super) fn report(
    failure: StepFailed,
    steps: &[Step],
    model: &ModelDef,
    inner: &Inner,
    touched: &[StreamRef],
    dialect: &dyn Dialect,
) -> StoryFailure {
    let events: Vec<(String, Vec<String>)> = touched
        .iter()
        .map(|name| {
            (
                name.to_string(),
                inner.stream(model, name).map_or_else(Vec::new, |data| {
                    data.events
                        .iter()
                        .map(|recorded| recorded.event.tag().to_string())
                        .collect()
                }),
            )
        })
        .collect();
    let reports = step_reports(
        &failure,
        steps
            .iter()
            .map(|step| (step.kind(), step.describe(dialect))),
    );
    let tail = render_report(&failure, &reports, &events);
    StoryFailure::failed(failure, reports, events, &tail)
}

impl StoryFailure {
    /// A failed step of a run with no events to show (a spec's, whose
    /// system is a black box): its message ends with the step list alone.
    pub(crate) fn of_steps(failure: StepFailed, steps: Vec<StepReport>) -> StoryFailure {
        let tail = render_steps(&failure, &steps).join("\n");
        StoryFailure::failed(failure, steps, Vec::new(), &tail)
    }

    /// A failed step, with what its message ends with after the reason.
    fn failed(
        failure: StepFailed,
        steps: Vec<StepReport>,
        events: Vec<(String, Vec<String>)>,
        tail: &str,
    ) -> StoryFailure {
        StoryFailure(Box::new(Failure {
            step: failure.step,
            order: Vec::new(),
            message: format!("{}\n\n{tail}", failure.message),
            reason: failure.message,
            steps,
            events,
        }))
    }
}

/// The story, step by step, with the failed step marked, and the events
/// so far: the tail of a failure message.
pub(super) fn render_report(
    failure: &StepFailed,
    steps: &[StepReport],
    events: &[(String, Vec<String>)],
) -> String {
    let mut lines = render_steps(failure, steps);
    lines.push("  events so far".to_string());
    if events.is_empty() {
        lines.push("    nothing".to_string());
    }
    for (stream, tags) in events {
        lines.push(format!(
            "    {stream}: {}",
            if tags.is_empty() {
                "nothing".to_string()
            } else {
                clip(&tags.join(" → "), 120)
            }
        ));
    }
    lines.join("\n")
}

/// The steps, one a line, with the failed step marked: ✓ passed, ✗
/// failed, blank: not run.
fn render_steps(failure: &StepFailed, steps: &[StepReport]) -> Vec<String> {
    let width = steps.len().to_string().len();
    let mut lines: Vec<String> = Vec::new();
    for s in steps {
        let mark = match s.status {
            StepStatus::Passed => "✓",
            StepStatus::Failed => "✗",
            StepStatus::NotRun => " ",
        };
        let head = format!("  {mark} {:>width$} {:<10} ", s.step, s.kind);
        let indent = " ".repeat(head.chars().count());
        if s.status != StepStatus::Failed {
            lines.push(format!("{head}{}", s.summary).trim_end().to_string());
            continue;
        }
        if let Some(Compared { expected, actual }) = failure.compared.as_deref() {
            // `Ref: expected X` / `     got      Y`, with the ref (if any) kept in front.
            let label = failure
                .label
                .as_ref()
                .map_or(String::new(), |label| format!("{label}: "));
            lines.push(format!("{head}{label}expected {expected}"));
            lines.push(format!(
                "{indent}{}got      {actual}",
                " ".repeat(label.chars().count())
            ));
        } else {
            lines.push(format!("{head}{}", s.summary).trim_end().to_string());
        }
        if let Some(detail) = &failure.detail {
            lines.push(format!("{indent}{detail}"));
        }
    }
    if failure.at_end {
        let head = format!("  ✗ {} {:<10} ", " ".repeat(width), "end");
        let mut detail = failure.detail.as_deref().unwrap_or("").lines();
        match detail.next() {
            Some(first) => lines.push(format!("{head}{first}")),
            None => lines.push(head.trim_end().to_string()),
        }
        for line in detail {
            lines.push(format!("{}{line}", " ".repeat(head.chars().count())));
        }
    }
    lines
}
