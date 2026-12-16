//! The search both verifications run: every sequence of up to `depth`
//! commands, by increasing length, then seeded random walks, each sequence
//! run by a front end that says what it broke. The shortest sequence found
//! that breaks each property is kept.

use crate::runtime::{Access, Accesses, FastMap, Ready, Scheduler, Unit};
use std::any::Any;
use std::future::{Future, poll_fn};
use std::hash::Hash;
use std::panic::{self, AssertUnwindSafe};
use std::task::Poll;

use super::{NotVerified, Report};
use crate::Verify;

#[derive(Debug)]
pub(super) struct Bounds {
    pub(super) depth: usize,
    pub(super) budget: usize,
    pub(super) walks: usize,
    pub(super) walk_length: usize,
    pub(super) seed: u64,
}

impl Default for Bounds {
    fn default() -> Bounds {
        Bounds { depth: 2, budget: 100_000, walks: 200, walk_length: 12, seed: 1 }
    }
}

/// What a [`Verify`] verifies: a model's rules, or a system behind a driver.
pub trait Verifiable: Sized {
    /// Verify it.
    fn verify(verify: Verify<Self>) -> impl Future<Output = Result<Report, NotVerified>>;
}

pub(super) const NO_COMMANDS: &str =
    "no commands were given: name the commands callers can send with .commands([act(...)])";

/// What runs one sequence for the search, and says what it broke.
pub(super) trait Runs {
    /// What a sequence breaks.
    type Property: Clone + Eq + Hash;
    /// How a finding shows the sequence that breaks its property.
    type Shown;
    /// What a sequence looks at: a report says how many times each was.
    type Looked: Eq + Hash;
    /// What a sequence did, step by step: what a finding shows.
    type Did;
    /// What a sequence is doing while it does it: what a panic reports.
    type Doing;
    /// What ends the search where it is.
    type Stop;
    /// Whether every pick is a command, so that a walk's sequence with some
    /// of them left out is still one: what a walk finds is then shrunk.
    const SHRINKS: bool;

    /// Whether every sequence also runs each reaction behind the others
    /// that wait with it, where they conflict (upstream's `reorder`).
    fn reorders(&self) -> bool;

    /// Run a sequence of `length` commands, each picked by `picks`, as is
    /// every answer and order it needs, keeping in `done` what it breaks.
    async fn run(
        &self,
        length: usize,
        picks: &mut dyn Picker,
        done: &mut Done<Self>,
    ) -> Result<(), Self::Stop>;

    /// The code the sequence ran panicked with `defect`, after what `done` says.
    fn died(&self, done: &mut Done<Self>, defect: String) -> Result<(), Self::Stop>;
}

pub(super) struct Finding<P, S> {
    pub(super) property: P,
    /// How long the sequence is: a shorter one replaces it. In commands,
    /// for a search that shrinks.
    pub(super) length: usize,
    pub(super) detail: String,
    pub(super) shown: S,
    /// Whether its sequence ran a unit behind one that was ready before it,
    /// which a story, running what is ready in the order written, does not.
    pub(super) out_of_order: bool,
}

pub(super) type FindingOf<R> = Finding<<R as Runs>::Property, <R as Runs>::Shown>;

/// What a sequence did so far, kept outside its run: a panic in the code
/// it runs leaves it to report.
pub(super) struct Done<R: Runs + ?Sized> {
    pub(super) trace: Vec<R::Did>,
    pub(super) doing: Option<R::Doing>,
    pub(super) findings: Vec<FindingOf<R>>,
    looked: FastMap<R::Looked, usize>,
}

impl<R: Runs + ?Sized> Done<R> {
    pub(super) fn look(&mut self, at: R::Looked) {
        self.look_times(at, 1);
    }

    pub(super) fn look_times(&mut self, at: R::Looked, times: usize) {
        *self.looked.entry(at).or_default() += times;
    }
}

/// How a breach was found. See [the module's example](crate::verify#examples).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// By running every sequence of up to its length: none shorter breaks it.
    Searched,
    /// By a random walk, then shrunk until no single command of it can be
    /// left out.
    Walk {
        /// Which walk found it, from 0: its seed is the seed plus it.
        walk: usize,
        /// How many commands the walk had sent when it broke the property.
        commands: usize,
    },
}

/// Why a search stopped before it was done.
pub(super) enum Halt<S> {
    /// The budget ran out: this says so.
    Budget(String),
    /// A sequence stopped it, while every sequence of its length was run (`walk` none) or on a walk.
    Stopped { stop: S, walk: Option<usize>, out_of_order: bool },
}

pub(super) struct Tally<R: Runs> {
    pub(super) looked: FastMap<R::Looked, usize>,
    /// The shortest finding kept for each property, and how it was found.
    pub(super) kept: FastMap<R::Property, (FindingOf<R>, Found)>,
    /// Sequences of up to `depth` commands run, and walks.
    pub(super) sequences: usize,
    /// The longest length every sequence of which was run.
    pub(super) searched: usize,
    pub(super) walks: usize,
    /// Sequences run to shrink what a walk found.
    pub(super) shrinks: usize,
}

impl<R: Runs> Default for Tally<R> {
    fn default() -> Tally<R> {
        Tally {
            looked: FastMap::default(),
            kept: FastMap::default(),
            sequences: 0,
            searched: 0,
            walks: 0,
            shrinks: 0,
        }
    }
}

impl<R: Runs> Tally<R> {
    /// Every sequence of up to `depth` commands, then the walks. A finding
    /// does not end the search: the walks look for what no short sequence
    /// breaks, and for shorter sequences.
    pub(super) async fn search(&mut self, runs: &R, bounds: &Bounds) -> Result<(), Halt<R::Stop>> {
        for length in 1..=bounds.depth {
            let mut picks = Exhaustive { reorder: runs.reorders(), ..Exhaustive::default() };
            loop {
                if self.sequences >= bounds.budget {
                    return Err(Halt::Budget(format!(
                        "the budget of {} sequences ran out before every sequence of {} commands was run",
                        bounds.budget, bounds.depth
                    )));
                }
                self.sequences += 1;
                let (found, ran) = self.sequence(runs, length, &mut picks).await;
                for finding in found {
                    self.keep(finding, Found::Searched);
                }
                let out_of_order = picks.out_of_order();
                ran.map_err(|stop| Halt::Stopped { stop, walk: None, out_of_order })?;
                if !picks.advance() {
                    break;
                }
            }
            self.searched = length;
        }
        for walk in 0..bounds.walks {
            let mut picks = Random::new(bounds.seed.wrapping_add(walk as u64));
            self.sequences += 1;
            self.walks += 1;
            let (found, ran) = self.sequence(runs, bounds.walk_length, &mut picks).await;
            for finding in found {
                let commands = finding.length;
                let finding = if R::SHRINKS && self.improves(&finding) {
                    let picked = &picks.picked[..commands];
                    self.shrink(runs, picked, finding, walk).await?
                } else {
                    finding
                };
                self.keep(finding, Found::Walk { walk, commands });
            }
            let out_of_order = picks.out_of_order();
            ran.map_err(|stop| Halt::Stopped { stop, walk: Some(walk), out_of_order })?;
        }
        Ok(())
    }

    /// Run one sequence, catching a panic in the code it runs: what it
    /// broke, and whether the search goes on.
    async fn sequence(
        &mut self,
        runs: &R,
        length: usize,
        picks: &mut dyn Picker,
    ) -> (Vec<FindingOf<R>>, Result<(), R::Stop>) {
        let mut done = Done {
            trace: Vec::new(),
            doing: None,
            findings: Vec::new(),
            looked: FastMap::default(),
        };
        let ran = unwinding(runs.run(length, picks, &mut done)).await;
        let ran = ran.unwrap_or_else(|payload| runs.died(&mut done, panic_message(&*payload)));
        let out_of_order = picks.out_of_order();
        for finding in &mut done.findings {
            finding.out_of_order = out_of_order;
        }
        for (at, times) in done.looked {
            *self.looked.entry(at).or_default() += times;
        }
        (done.findings, ran)
    }

    /// Whether shrinking `finding` may give a shorter one than is kept:
    /// every sequence up to `searched` commands was run, so one found by
    /// them, or one command longer, is a shortest one.
    fn improves(&self, finding: &FindingOf<R>) -> bool {
        (self.kept.get(&finding.property)).is_none_or(|(kept, _)| kept.length > self.searched + 1)
    }

    /// Leave out what of `picks` the finding does not need: halves, then
    /// quarters, ... then one command at a time, keeping each cut after which
    /// the property still breaks, until no single command can go.
    async fn shrink(
        &mut self,
        runs: &R,
        picks: &[usize],
        found: FindingOf<R>,
        walk: usize,
    ) -> Result<FindingOf<R>, Halt<R::Stop>> {
        let property = found.property.clone();
        let mut best = (picks.to_vec(), found);
        let mut chunk = (best.0.len() / 2).max(1);
        loop {
            let mut start = 0;
            let mut cut = false;
            while start < best.0.len() {
                let end = (start + chunk).min(best.0.len());
                let candidate: Vec<usize> = [&best.0[..start], &best.0[end..]].concat();
                self.shrinks += 1;
                let mut replay = Exhaustive::replaying(&candidate);
                let (found, ran) = self.sequence(runs, candidate.len(), &mut replay).await;
                ran.map_err(|stop| Halt::Stopped { stop, walk: Some(walk), out_of_order: false })?;
                match found.into_iter().find(|finding| finding.property == property) {
                    Some(finding) => {
                        best = (candidate[..finding.length].to_vec(), finding);
                        cut = true;
                    }
                    None => start += chunk,
                }
            }
            if chunk > 1 {
                chunk /= 2;
            } else if !cut {
                return Ok(best.1);
            }
        }
    }

    /// Keep a finding unless one as short is kept for its property: by
    /// increasing length, the first found is a shortest one.
    fn keep(&mut self, finding: FindingOf<R>, found: Found) {
        let shorter =
            (self.kept.get(&finding.property)).is_none_or(|(kept, _)| finding.length < kept.length);
        if shorter {
            self.kept.insert(finding.property.clone(), (finding, found));
        }
    }
}

/// What picks each step of a sequence: its command, the answer each call
/// is given, and, as its scheduler, the order of what is ready.
pub(super) trait Picker: Scheduler {
    fn pick(&mut self, among: usize) -> usize;

    /// A command was sent, or the clock moved: what it sets off is a move of its own.
    fn next_move(&mut self) {}

    /// Whether the run so far ran a unit behind one that was ready before it.
    fn out_of_order(&self) -> bool;
}

/// Every pick in turn, depth first: each run replays the picks before the
/// last one that has more to try. What is ready runs in order; with
/// `reorder`, a unit that ran first and conflicts with one that waited
/// beside it is also run behind every unit that waited beside it, once a move.
#[derive(Default)]
struct Exhaustive {
    path: Vec<(usize, usize)>,
    depth: usize,
    reorder: bool,
    run: Reordered,
}

/// How far a run reordered what was ready.
#[derive(Default)]
struct Reordered {
    accessed: Accesses,
    /// Each choice a unit ran first at, by its place in the path, and the units that waited beside it.
    firsts: Vec<(usize, Unit, Vec<Unit>)>,
    /// The unit run behind the others, and those it waits behind while any of them is ready.
    behind: Option<(Unit, Vec<Unit>)>,
    /// Whether this move ran a unit behind the others.
    spent: bool,
    /// Whether the run ran a unit behind one that was ready before it.
    out_of_order: bool,
}

impl Exhaustive {
    /// The picks given, then the first of each.
    fn replaying(picks: &[usize]) -> Exhaustive {
        Exhaustive {
            path: picks.iter().map(|&pick| (pick + 1, pick)).collect(),
            ..Exhaustive::default()
        }
    }

    /// Move to the next run; `false` when every one was tried. A unit that
    /// ran first and conflicts with one that waited beside it is run behind them next.
    fn advance(&mut self) -> bool {
        let Reordered { accessed, firsts, .. } = std::mem::take(&mut self.run);
        for (at, first, beside) in firsts {
            if beside.iter().any(|other| accessed.conflict(&first, other)) {
                self.path[at].0 = 2;
            }
        }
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

impl Picker for Exhaustive {
    fn pick(&mut self, among: usize) -> usize {
        if self.depth == self.path.len() {
            self.path.push((among, 0));
        }
        self.depth += 1;
        self.path[self.depth - 1].1.min(among - 1)
    }

    fn next_move(&mut self) {
        self.run.spent = false;
    }

    fn out_of_order(&self) -> bool {
        self.run.out_of_order
    }
}

impl Scheduler for Exhaustive {
    fn choose(&mut self, ready: &[Ready]) -> usize {
        if !self.reorder {
            return 0;
        }
        let run = &mut self.run;
        if let Some((unit, waited)) = &run.behind {
            if ready.iter().any(|ready| waited.contains(&ready.unit)) {
                let other = ready.iter().position(|ready| ready.unit != *unit).unwrap_or(0);
                run.out_of_order |= other != 0;
                return other;
            }
            run.behind = None;
        }
        // A delivery again already runs behind what else waited: it is neither moved nor passed.
        let first = &ready[0].unit;
        let beside: Vec<Unit> = (ready[1..].iter())
            .map(|ready| ready.unit.clone())
            .filter(|unit| unit.task.redelivered().is_none())
            .collect();
        if run.spent || first.task.redelivered().is_some() || beside.is_empty() {
            return 0;
        }
        let at = self.depth;
        self.depth += 1;
        if at == self.path.len() {
            self.path.push((1, 0));
            run.firsts.push((at, first.clone(), beside.clone()));
        }
        if self.path[at].1 == 0 {
            return 0;
        }
        run.spent = true;
        run.out_of_order = true;
        run.behind = Some((first.clone(), beside));
        1
    }

    fn ran(&mut self, unit: &Unit, access: Access) {
        if self.reorder {
            self.run.accessed.ran(unit, access);
        }
    }

    fn tracks_access(&self) -> bool {
        self.reorder
    }
}

/// Every pick and order at random, from a seed: the same seed picks the same.
struct Random {
    state: u64,
    picked: Vec<usize>,
    /// Whether it ran a unit behind one that was ready before it.
    out_of_order: bool,
}

impl Random {
    fn new(seed: u64) -> Random {
        Random {
            state: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
            picked: Vec::new(),
            out_of_order: false,
        }
    }

    fn below(&mut self, among: usize) -> usize {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        (x.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % among.max(1)
    }
}

impl Picker for Random {
    fn pick(&mut self, among: usize) -> usize {
        let pick = self.below(among);
        self.picked.push(pick);
        pick
    }

    fn out_of_order(&self) -> bool {
        self.out_of_order
    }
}

impl Scheduler for Random {
    fn choose(&mut self, ready: &[Ready]) -> usize {
        let chosen = self.below(ready.len());
        self.out_of_order |= chosen != 0;
        chosen
    }
    fn ran(&mut self, _: &Unit, _: Access) {}
}

/// Poll `run`, catching a panic: the payload it panicked with. What `run`
/// left behind when it panicked is dropped inside the catch too (a runtime's
/// releases run as it is dropped), so a second panic there is caught as well.
async fn unwinding<T>(run: impl Future<Output = T>) -> Result<T, Box<dyn Any + Send>> {
    let mut run = Box::pin(run);
    // Unwind safe: a sequence that panics is over, and what it ran on is dropped here.
    let ran = poll_fn(|cx| match panic::catch_unwind(AssertUnwindSafe(|| run.as_mut().poll(cx))) {
        Ok(Poll::Ready(done)) => Poll::Ready(Ok(done)),
        Ok(Poll::Pending) => Poll::Pending,
        Err(payload) => Poll::Ready(Err(payload)),
    })
    .await;
    if ran.is_err() {
        let _ = panic::catch_unwind(AssertUnwindSafe(move || drop(run)));
    }
    ran
}

#[must_use]
pub(crate) fn panic_message(payload: &(dyn Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "a panic with a payload that is not a string".to_string()
    }
}
