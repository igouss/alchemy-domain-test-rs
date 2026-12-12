//! A story, written back as the steps that make it: a typed story's, or a
//! dynamic one's (its values each a `Val::new(..)`), which paste into a
//! `#[story]` and run. Values are as the dialect shows them (their `Debug`
//! form in Rust); a redacted one is never printed, and a check the story's
//! code holds is a comment. Every step that is code is written by the one
//! printer of stories, [`ScriptStep`], which also writes what `Verify`
//! prints: a printed story, pasted, writes itself back as it printed. Every
//! other step that looks inside the model is a comment: its line in a report.

use crate::dynamic::{Advance, ServiceKey, Val};
use crate::message::Exit;
use crate::story::{Check, Dialect, Expects, ScriptStep};
use crate::time::ClockAt;

use super::script::written_lines;
use super::{Expecting, QueryStep, Step};

/// The story, one step a line: `Story::new()` and its steps, or `dynamic`
/// (how a dynamic story of it starts) when a step names a block of a system
/// defined at run time.
pub(super) fn render(steps: &[Step], dynamic: &str, dialect: &dyn Dialect) -> String {
    let typed = steps.iter().all(is_typed);
    let head = if typed { "Story::new()" } else { dynamic };
    let written = Written { typed, dialect };
    let mut lines = Vec::new();
    let mut steps = steps.iter().peekable();
    while let Some(step) = steps.next() {
        let refused = steps.next_if(|next| is_rejection(step, next));
        lines.push(match written.step(step, refused) {
            Some(step) => step.to_string(),
            None => format!("// {} {}", step.kind(), step.describe(dialect)),
        });
    }
    written_lines(head, lines.into_iter(), "").collect::<Vec<_>>().join("\n")
}

/// Whether `next` is the rejection of the command `step` sends, as a story `Verify` prints has.
fn is_rejection(step: &Step, next: &Step) -> bool {
    matches!((step, next), (Step::When { command_id: None, .. }, Step::Rejected { .. }))
}

/// Whether a typed story writes the step: every block it names is named by
/// its Rust type, rather than one of a system defined at run time, and it
/// moves the clock as a typed story does (forward, by a `Duration`).
fn is_typed(step: &Step) -> bool {
    let key = match step {
        Step::When { command, .. } => &command.key,
        Step::Query(step) => &step.query,
        Step::Read(step) => step.read.of(),
        Step::Provide { .. } => return false,
        Step::ProvideWith { key, .. } => return matches!(key, ServiceKey::Type(_)),
        Step::Given { stream, .. }
        | Step::Then { stream, .. }
        | Step::State { stream, .. }
        | Step::Revise { stream, .. } => &stream.key,
        Step::View { view, .. } | Step::Emitted { view, .. } => view,
        Step::Start { saga, .. } | Step::Signal { saga, .. } | Step::Saga { saga, .. } => saga,
        Step::Advance { by } => return matches!(by, Advance::By(_)),
        Step::Call { op, .. } | Step::Answer { op, .. } | Step::Returned { op, .. } => {
            return op.is_typed();
        }
        _ => return true,
    };
    key.ty.is_some()
}

/// How a story's values are written: as the dialect shows them in a typed
/// story, and each a `Val` of that in a dynamic one.
struct Written<'a> {
    typed: bool,
    dialect: &'a dyn Dialect,
}

impl Written<'_> {
    /// A value, as the story writes it.
    fn value(&self, value: &Val) -> String {
        self.written(self.dialect.show(value))
    }

    /// A value as the dialect shows it, as the story writes it.
    fn written(&self, shown: String) -> String {
        if self.typed { shown } else { format!("Val::new({shown})") }
    }

    /// The step as code, and the rejection after it with it (`refused`); `None` for a step
    /// that is a comment.
    fn step(&self, step: &Step, refused: Option<&Step>) -> Option<ScriptStep> {
        let typed = self.typed;
        Some(match (step, refused) {
            (Step::When { command, .. }, Some(Step::Rejected { rejection })) => {
                ScriptStep::Rejected {
                    command: self.value(&command.command),
                    rejection: self.value(rejection),
                }
            }
            (Step::When { command, command_id: None, .. }, _) => {
                ScriptStep::When(self.value(&command.command))
            }
            (Step::When { command, command_id: Some(id), .. }, _) => {
                ScriptStep::WhenAs { id: id.clone(), command: self.value(&command.command) }
            }
            (Step::Rejected { rejection }, _) => ScriptStep::Rejection(self.value(rejection)),
            (Step::Replied { reply }, _) => ScriptStep::Replied(self.value(reply)),
            (Step::Query(query), _) => self.asked(query),
            (Step::Carry { shown: Some(shown), .. }, _) => ScriptStep::Provide(shown.clone()),
            (Step::Provide { service, shown, .. }, _) => {
                ScriptStep::ProvideNamed { name: service.to_string(), value: shown.clone() }
            }
            (Step::Clock { at: ClockAt::At(at) }, _) => ScriptStep::Clock(*at),
            (Step::Clock { at: ClockAt::Invalid(text) }, _) => ScriptStep::ClockText(text.clone()),
            (Step::Advance { by: Advance::By(by) }, _) => ScriptStep::Advance(*by),
            (Step::Advance { by: Advance::Back(by) }, _) => ScriptStep::AdvanceBack(*by),
            (Step::Advance { by: Advance::Invalid(text) }, _) => {
                ScriptStep::AdvanceText(text.clone())
            }
            (Step::Holds { name, as_provided: true, .. }, _) if typed => {
                ScriptStep::HoldsAsProvided(name.to_string())
            }
            (Step::Holds { name, .. }, _) => ScriptStep::Holds(name.to_string()),
            (Step::Then { stream, events }, _) if typed => ScriptStep::Then {
                aggregate: stream.aggregate().to_string(),
                target: stream.stream.key().to_string(),
                events: events.ungrouped()?.iter().map(|event| self.value(event)).collect(),
            },
            (Step::Call { op, check }, _)
                if typed && op.tag.is_none() && check.shows_expected() =>
            {
                ScriptStep::Call {
                    operation: op.operation.shown.to_string(),
                    args: check.show(self.dialect),
                }
            }
            (Step::Answer { op, answer }, _) if typed && op.tag.is_none() => ScriptStep::Answer {
                operation: op.operation.shown.to_string(),
                answer: match answer {
                    Exit::Success(value) => Ok(self.value(value)),
                    Exit::Failure(error) => Err(self.value(error)),
                    Exit::Die(_) => return None,
                },
            },
            _ => return None,
        })
    }

    /// A query step, each value as the story writes it.
    fn asked(&self, step: &QueryStep) -> ScriptStep {
        let expected =
            |check: &Check| check.shows_expected().then(|| self.written(check.show(self.dialect)));
        ScriptStep::Query {
            query: step.query.name().to_string(),
            dynamic: !self.typed,
            input: self.value(&step.input),
            page: step.page.clone(),
            expects: match &step.expecting {
                Expecting::Answer(check) => Expects::Answer(expected(check)),
                Expecting::Rows { row, checks } => Expects::Rows {
                    row: row.to_string(),
                    rows: checks.iter().map(expected).collect(),
                },
                Expecting::Holds => Expects::Holds,
                Expecting::Rejection => Expects::Rejection,
            },
        }
    }
}
