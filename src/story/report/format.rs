use super::{FailedWhere, Mismatch, StepReport, StepStatus, clipped_joined};
use crate::block::StreamRef;
use std::fmt;

/// Minimum column width reserved for a step's kind label (e.g. `Given`, `Rejected`).
const KIND_WIDTH: usize = 10;
/// Columns before a step's summary outside the step number and kind: `"  ✓ "` + `" "` + `" "`.
const STEP_GUTTER: usize = 6;

fn head_width(step_width: usize, kind_len: usize) -> usize {
    STEP_GUTTER + step_width + kind_len.max(KIND_WIDTH)
}

fn digits(n: usize) -> usize {
    (n.max(1).ilog10() as usize) + 1
}

pub(super) fn write_report(
    f: &mut fmt::Formatter<'_>,
    where_failed: &FailedWhere,
    steps: &[StepReport],
    events: &[(StreamRef, Vec<String>)],
) -> fmt::Result {
    write_steps(f, where_failed, steps)?;
    if !steps.is_empty() || matches!(where_failed, FailedWhere::End { .. }) {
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

pub(super) fn write_steps(
    f: &mut fmt::Formatter<'_>,
    where_failed: &FailedWhere,
    steps: &[StepReport],
) -> fmt::Result {
    let width = digits(steps.len());
    for (index, step) in steps.iter().enumerate() {
        if index > 0 {
            f.write_str("\n")?;
        }
        write_step(f, where_failed, step, width)?;
    }
    if let FailedWhere::End { detail } = where_failed {
        if !steps.is_empty() {
            f.write_str("\n")?;
        }
        write_end_failure(f, detail.as_deref(), width)?;
    }
    Ok(())
}

fn write_step(
    f: &mut fmt::Formatter<'_>,
    where_failed: &FailedWhere,
    step: &StepReport,
    width: usize,
) -> fmt::Result {
    let mark = match step.status {
        StepStatus::Passed => "✓",
        StepStatus::Failed => "✗",
        StepStatus::NotRun => " ",
    };
    let (compared, detail) = match where_failed {
        FailedWhere::Step { compared, detail, .. } if step.status == StepStatus::Failed => {
            (compared.as_ref(), detail.as_deref())
        }
        _ => (None, None),
    };
    if let Some(Mismatch { about, expected, actual }) = compared {
        // `Ref: expected X` / `     got      Y`, with the ref (if any) kept in front.
        let head_w = head_width(width, step.kind.as_str().len());
        let label_w = about.as_ref().map_or(0, |a| a.chars().count() + 2);
        write!(f, "  {mark} {:>width$} {:<KIND_WIDTH$} ", step.step, step.kind)?;
        if let Some(about) = about {
            write!(f, "{about}: ")?;
        }
        write!(f, "expected {expected}\n{:head_w$}{:label_w$}got      {actual}", "", "")?;
    } else {
        let summary = step.summary.trim_end();
        if summary.is_empty() {
            write!(f, "  {mark} {:>width$} {}", step.step, step.kind)?;
        } else {
            write!(f, "  {mark} {:>width$} {:<KIND_WIDTH$} {summary}", step.step, step.kind)?;
        }
    }
    if let Some(detail) = detail {
        let head_w = head_width(width, step.kind.as_str().len());
        write!(f, "\n{:head_w$}{detail}", "")?;
    }
    Ok(())
}

fn write_end_failure(
    f: &mut fmt::Formatter<'_>,
    detail: Option<&str>,
    width: usize,
) -> fmt::Result {
    let head_w = head_width(width, "end".len());
    let mut lines = detail.unwrap_or("").lines();
    match lines.next() {
        Some(first) => write!(f, "  ✗ {:width$} {:<KIND_WIDTH$} {first}", "", "end")?,
        None => write!(f, "  ✗ {:width$} end", "")?,
    }
    for line in lines {
        write!(f, "\n{:head_w$}{line}", "")?;
    }
    Ok(())
}
