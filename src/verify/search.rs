use super::{RuleId, Stopped};
use crate::dynamic::{Name, Val};
use crate::runtime::{Access, Ready, Scheduler, Unit};
use crate::spec::render;
use crate::story::Sending;
use crate::time::Timestamp;
use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

/// How far a search goes: every sequence of up to `depth` commands, as
/// many as `budget` allows, then `walks` random walks of `walk_length`
/// commands each, picked from `seed`.
pub(super) struct Bounds {
    pub(super) depth: usize,
    pub(super) budget: usize,
    pub(super) walks: usize,
    pub(super) walk_length: usize,
    pub(super) seed: u64,
}

impl Default for Bounds {
    fn default() -> Bounds {
        Bounds {
            depth: 2,
            budget: 100_000,
            walks: 200,
            walk_length: 12,
            seed: 1,
        }
    }
}

impl Stopped {
    /// What every model keeps, broken by the sequence that did `trace`.
    pub(super) fn new(property: &'static str, detail: impl Into<String>, trace: &[Did]) -> Stopped {
        Stopped {
            property,
            detail: detail.into(),
            story: steps(trace),
        }
    }
}

/// The shortest sequence found that breaks a rule.
pub(super) struct Found {
    /// What was wrong when it broke.
    pub(super) detail: String,
    /// The sequence, as the steps of a story.
    pub(super) story: Vec<String>,
    /// How many things the sequence did: a shorter one replaces it.
    length: usize,
}

/// The steps of a story that do what a sequence did.
fn steps(trace: &[Did]) -> Vec<String> {
    trace.iter().flat_map(Did::as_steps).collect()
}

/// What a sequence did so far, kept outside its run: a panic in the
/// model's code leaves it to report.
#[derive(Default)]
pub(super) struct Done {
    pub(super) trace: Vec<Did>,
    /// The command being sent, while one is.
    pub(super) sending: Option<Sending>,
}

/// What a sequence did, kept as it was done: only a sequence that breaks a rule is printed.
pub(super) enum Did {
    /// A command, and the rejection it was refused with, if it was.
    Sent(Sending, Option<Val>),
    /// A call's operation and arguments, and the answer it was given, as a step.
    Answered(Name, Val, Rc<str>),
    Clock(i64),
    /// The model's code panicked: while the command was being sent, if one was.
    Died {
        sending: Option<Sending>,
        defect: String,
    },
}

impl Did {
    /// The steps of a story that do the same.
    pub(super) fn as_steps(&self) -> Vec<String> {
        match self {
            Did::Sent(command, None) => vec![format!(".when({command:?})")],
            Did::Sent(command, Some(rejection)) => {
                vec![format!(".when({command:?})  // rejected: {rejection:?}")]
            }
            Did::Answered(operation, args, answer) => vec![
                format!(".call::<{operation}>(|op| *op == {args:?})"),
                answer.to_string(),
            ],
            Did::Clock(at) => vec![render::clock_step(Timestamp::from_millis(*at))],
            Did::Died { sending, defect } => {
                // A message of several lines stays a comment on each.
                let mut lines = defect.lines();
                let first = lines.next().unwrap_or_default();
                let died = match sending {
                    Some(command) => format!(".when({command:?})  // dies: {first}"),
                    None => format!("// dies: {first}"),
                };
                std::iter::once(died)
                    .chain(lines.map(|line| format!("//   {line}")))
                    .collect()
            }
        }
    }
}

pub(super) trait Picker {
    fn pick(&mut self, among: usize) -> usize;
}

/// Every pick in turn, depth first: each run replays the picks before the last one that has more to try.
#[derive(Default)]
pub(super) struct Exhaustive {
    pub(super) path: Vec<(usize, usize)>,
    pub(super) depth: usize,
}

impl Picker for Exhaustive {
    fn pick(&mut self, among: usize) -> usize {
        if self.depth == self.path.len() {
            self.path.push((among, 0));
        }
        self.depth += 1;
        self.path[self.depth - 1].1.min(among - 1)
    }
}

impl Exhaustive {
    /// Move to the next run; `false` when every one was tried.
    pub(super) fn advance(&mut self) -> bool {
        self.path.truncate(self.depth);
        self.depth = 0;
        while let Some((among, chosen)) = self.path.pop() {
            if chosen + 1 < among {
                self.path.push((among, chosen + 1));
                return true;
            }
        }
        false
    }
}

#[derive(Clone)]
pub(super) struct Random(Rc<Cell<u64>>);

impl Random {
    pub(super) fn new(seed: u64) -> Random {
        Random(Rc::new(Cell::new(
            seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
        )))
    }
    pub(super) fn below(&self, among: usize) -> usize {
        let mut x = self.0.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0.set(x);
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % among.max(1)
    }
}
impl Picker for Random {
    fn pick(&mut self, among: usize) -> usize {
        self.below(among)
    }
}
impl Scheduler for Random {
    fn choose(&mut self, ready: &[Ready]) -> usize {
        self.below(ready.len())
    }
    fn ran(&mut self, _: &Unit, _: Access) {}
}

#[derive(Default)]
pub(super) struct Tally {
    pub(super) seen: HashMap<RuleId, usize>,
    pub(super) reached: HashMap<RuleId, usize>,
    /// Each rule a sequence broke, with the shortest sequence found that does.
    pub(super) broken: HashMap<RuleId, Found>,
    pub(super) sequences: usize,
}

impl Tally {
    /// The sequence that did `trace` breaks `rule`: kept unless a sequence
    /// that did no more already breaks it, as upstream keeps the shortest
    /// story of each rule.
    pub(super) fn broke(&mut self, rule: &RuleId, detail: impl FnOnce() -> String, trace: &[Did]) {
        if self
            .broken
            .get(rule)
            .is_none_or(|found| trace.len() < found.length)
        {
            self.broken.insert(
                rule.clone(),
                Found {
                    detail: detail(),
                    story: steps(trace),
                    length: trace.len(),
                },
            );
        }
    }
}
