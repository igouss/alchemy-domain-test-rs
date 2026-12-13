//! A story, written back as the steps that make it, which paste into a
//! `#[story]` and run. Values are as the dialect shows them (as code in
//! Rust, [`Message::fmt_code`](crate::Message::fmt_code)); a redacted one is
//! never printed, and a check the story's code holds is a comment. Every step that is code is written by the one
//! printer of stories, [`ScriptStep`], which also writes what `Verify`
//! prints: a printed story, pasted, writes itself back as it printed. Every
//! other step that looks inside the model is a comment: its line in a report.

use crate::Exit;
use crate::dynamic::Val;
use crate::story::{Check, Dialect, Expects, ScriptStep};
use crate::time::ClockAt;

use super::script::written_lines;
use super::{Expecting, QueryStep, Step};

pub(super) fn render(steps: &[Step], dialect: &dyn Dialect) -> String {
    let written = Written { dialect };
    let mut lines = Vec::new();
    let mut steps = steps.iter().peekable();
    while let Some(step) = steps.next() {
        let refused = steps.next_if(|next| is_rejection(step, next));
        lines.push(match written.step(step, refused) {
            Some(step) => step.to_string(),
            None => format!("// {} {}", step.kind(), step.describe(dialect)),
        });
    }
    written_lines("Story::new()", lines.into_iter(), "").collect::<Vec<_>>().join("\n")
}

/// Whether `next` is the rejection of the command `step` sends, as a story `Verify` prints has.
fn is_rejection(step: &Step, next: &Step) -> bool {
    matches!((step, next), (Step::When { command_id: None, .. }, Step::Rejected { .. }))
}

struct Written<'a> {
    dialect: &'a dyn Dialect,
}

impl Written<'_> {
    fn value(&self, value: &Val) -> String {
        self.dialect.show(value)
    }

    /// The step as code, and the rejection after it with it (`refused`); `None` for a step
    /// that is a comment.
    fn step(&self, step: &Step, refused: Option<&Step>) -> Option<ScriptStep> {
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
            (Step::Carry { carries, .. }, _) => ScriptStep::Provide(carries.shown()?.to_string()),
            (Step::Clock { at: ClockAt::At(at) }, _) => ScriptStep::Clock(*at),
            (Step::Clock { at: ClockAt::Invalid(text) }, _) => ScriptStep::ClockText(text.clone()),
            (Step::Advance { by }, _) => ScriptStep::Advance(by.by()?),
            (Step::Holds { name, check }, _) => {
                ScriptStep::Holds { name: name.to_string(), probing: check.probing() }
            }
            (Step::HoldsRule { rule }, _) => ScriptStep::HoldsRule {
                owner: rule.owner()?.to_string(),
                rule: rule.rule().to_string(),
            },
            (Step::Then { stream, events }, _) => ScriptStep::Then {
                aggregate: stream.aggregate().to_string(),
                target: stream.stream.key().to_string(),
                events: events.ungrouped()?.iter().map(|event| self.value(event)).collect(),
            },
            (Step::Call { op, check }, _) if op.tag.is_none() && check.shows_expected() => {
                ScriptStep::Call {
                    operation: op.operation.shown.to_string(),
                    args: check.show(self.dialect),
                }
            }
            (Step::Answer { op, answer }, _) if op.tag.is_none() => {
                let operation = op.operation.shown.to_string();
                match answer {
                    Exit::Success(output) => {
                        ScriptStep::Succeed { operation, output: self.value(output) }
                    }
                    Exit::Failure(error) => {
                        ScriptStep::Fail { operation, error: self.value(error) }
                    }
                    Exit::Die(_) => return None,
                }
            }
            _ => return None,
        })
    }

    fn asked(&self, step: &QueryStep) -> ScriptStep {
        let expected = |check: &Check| check.shows_expected().then(|| check.show(self.dialect));
        ScriptStep::Query {
            query: step.query.name().to_string(),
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
