use crate::runtime::Scheduler;
use crate::story::AnyCommand;
use crate::time::Timestamp;
use crate::value::Opaque;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

pub(super) struct Broken {
    pub(super) rule: String,
    pub(super) detail: String,
    pub(super) trace: Vec<String>,
}

impl Broken {
    pub(super) fn new(rule: impl Into<String>, detail: impl Into<String>, trace: &[Did]) -> Broken {
        Broken {
            rule: rule.into(),
            detail: detail.into(),
            trace: trace.iter().flat_map(Did::as_steps).collect(),
        }
    }
}

/// What a sequence did, kept as it was done: only a sequence that breaks a rule is printed.
pub(super) enum Did {
    /// A command, and the rejection it was refused with, if it was.
    Sent(Rc<dyn AnyCommand>, Option<Rc<dyn Opaque>>),
    /// A call's operation and arguments, and the answer it was given, as a step.
    Answered(&'static str, Rc<dyn Opaque>, Rc<str>),
    Clock(i64),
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
            Did::Clock(at) => vec![format!(".clock({:?})", Timestamp(*at).to_iso())],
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
pub(super) struct Random(Rc<RefCell<u64>>);

impl Random {
    pub(super) fn new(seed: u64) -> Random {
        Random(Rc::new(RefCell::new(
            seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
        )))
    }
    pub(super) fn below(&self, among: usize) -> usize {
        let mut x = self.0.borrow_mut();
        *x ^= *x << 13;
        *x ^= *x >> 7;
        *x ^= *x << 17;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % among.max(1)
    }
}
impl Picker for Random {
    fn pick(&mut self, among: usize) -> usize {
        self.below(among)
    }
}
impl Scheduler for Random {
    fn choose(&mut self, ready: &[String]) -> usize {
        self.below(ready.len())
    }
    fn ran(&mut self, _: &str, _: &[String]) {}
}

#[derive(Default)]
pub(super) struct Tally {
    pub(super) seen: HashMap<String, usize>,
    pub(super) reached: HashMap<String, usize>,
    pub(super) sequences: usize,
}
