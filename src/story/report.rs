use crate::runtime::Inner;
use crate::value::{clip, tag_of};
use std::fmt;
use std::fmt::Debug;

use super::Step;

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

/// A failed story expectation. `message` starts with `reason`, then lists
/// every step (✓ passed, ✗ failed, blank: not run) and the events each touched
/// aggregate committed so far.
#[derive(Clone, Debug)]
pub struct StoryFailure {
    /// The step that failed (the last step for a failure at the end of the story).
    pub step: usize,
    pub message: String,
    /// Why the story failed, without the step list.
    pub reason: String,
    pub steps: Vec<StepReport>,
    /// The tags of the events committed so far, per touched aggregate (`Aggregate/id`).
    pub events: Vec<(String, Vec<String>)>,
    /// When the story failed only in another order of its concurrent work:
    /// what ran earlier than it was queued. Empty otherwise.
    pub order: Vec<String>,
}

impl fmt::Display for StoryFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for StoryFailure {}

/// A failure inside the runner, before it is turned into a [`StoryFailure`].
#[derive(Default)]
pub(super) struct StepFailed {
    pub(super) step: usize,
    pub(super) message: String,
    /// The failure is about the whole story, not one step.
    pub(super) at_end: bool,
    pub(super) expected: Option<String>,
    pub(super) actual: Option<String>,
    /// What the expected / actual pair is about, e.g. `Counter/c-1`.
    pub(super) label: Option<String>,
    /// A line to print under the failed step.
    pub(super) detail: Option<String>,
}

impl StepFailed {
    pub(super) fn compared(
        mut self,
        expected: impl Into<String>,
        actual: impl Into<String>,
    ) -> Self {
        self.expected = Some(expected.into());
        self.actual = Some(actual.into());
        self
    }
    pub(super) fn labelled(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }
}

/// Turn a failed step into a failure that shows the whole story.
pub(super) fn report(
    failure: StepFailed,
    steps: &[Step],
    inner: &Inner,
    touched: &[String],
) -> StoryFailure {
    let events: Vec<(String, Vec<String>)> = touched
        .iter()
        .map(|name| {
            (
                name.clone(),
                inner.stream(name).map_or_else(Vec::new, |data| {
                    (0..data.len()).map(|at| tag_of(data.event(at))).collect()
                }),
            )
        })
        .collect();
    let reports: Vec<StepReport> = steps
        .iter()
        .enumerate()
        .map(|(index, step)| StepReport {
            step: index + 1,
            kind: step.kind(),
            status: if index + 1 < failure.step || (failure.at_end && index + 1 == failure.step) {
                StepStatus::Passed
            } else if index + 1 == failure.step {
                StepStatus::Failed
            } else {
                StepStatus::NotRun
            },
            summary: step.describe(),
        })
        .collect();
    StoryFailure {
        step: failure.step,
        order: Vec::new(),
        message: format!(
            "{}\n\n{}",
            failure.message,
            render_report(&failure, &reports, &events)
        ),
        reason: failure.message,
        steps: reports,
        events,
    }
}

/// The story, step by step, with the failed step marked: the tail of a failure message.
pub(super) fn render_report(
    failure: &StepFailed,
    steps: &[StepReport],
    events: &[(String, Vec<String>)],
) -> String {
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
        if let (Some(expected), Some(actual)) = (&failure.expected, &failure.actual) {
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
