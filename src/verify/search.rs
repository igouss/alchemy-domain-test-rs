//! The search both verifications run: every sequence of up to `depth`
//! commands, by increasing length, then seeded random walks, each sequence
//! run by a front end that says what it broke. The shortest sequence found
//! that breaks each property is kept.

mod picker;

use picker::{Exhaustive, Random};
pub(super) use picker::{Picker, Replay};

use crate::runtime::FastMap;
use std::any::Any;
use std::collections::hash_map::Entry;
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
    /// Verify it by searching every short sequence and random walks.
    fn verify(verify: Verify<Self>) -> impl Future<Output = Result<Report, NotVerified>>;

    /// Run one explicit sequence of commands against this verification setup.
    fn verify_trace(
        verify: &Verify<Self>,
        actions: &[super::Action],
    ) -> impl Future<Output = Result<Report, NotVerified>>;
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
        &mut self,
        length: usize,
        picks: &mut dyn Picker,
        done: &mut Done<Self>,
    ) -> Result<(), Self::Stop>;

    /// Run this run's explicit sequence of actions in order, keeping in `done`
    /// what it breaks.
    async fn run_trace(
        &mut self,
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
    pub(super) picked: usize,
    pub(super) detail: String,
    pub(super) shown: S,
    /// Whether its sequence ran a unit behind one that was ready before it,
    /// which a story, running what is ready in the order written, does not.
    pub(super) out_of_order: bool,
}

/// The payload of a [`Finding`] stored in [`Tally::kept`] under its property key.
pub(super) struct Kept<S> {
    pub(super) length: usize,
    pub(super) picked: usize,
    pub(super) detail: String,
    pub(super) shown: S,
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

/// Scoped RAII guard that clears [`Done::doing`] on normal exit while leaving
/// it intact when unwinding from a panic so [`Runs::died`] can report it.
pub(super) struct DoingGuard<'a, R: Runs + ?Sized> {
    doing: &'a mut Option<R::Doing>,
}

impl<R: Runs + ?Sized> Drop for DoingGuard<'_, R> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            *self.doing = None;
        }
    }
}

impl<R: Runs + ?Sized> Done<R> {
    pub(super) fn enter(&mut self, doing: R::Doing) -> DoingGuard<'_, R> {
        self.doing = Some(doing);
        DoingGuard { doing: &mut self.doing }
    }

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

/// Which phase of the search produced a stop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SearchOrigin {
    Exhaustive,
    Walk(usize),
}

/// A stop reached by a sequence, with the phase and scheduling mode that hit it.
pub(super) struct StoppedAt<S> {
    pub(super) stop: S,
    pub(super) origin: SearchOrigin,
    pub(super) out_of_order: bool,
}

/// Why a search stopped before it was done.
pub(super) enum Halt<S> {
    /// The budget ran out: this says so.
    Budget(String),
    /// A sequence stopped it.
    Stopped(StoppedAt<S>),
}

pub(super) struct Tally<R: Runs> {
    pub(super) looked: FastMap<R::Looked, usize>,
    /// The shortest finding kept for each property, and how it was found.
    pub(super) kept: FastMap<R::Property, (Kept<R::Shown>, Found)>,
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
    pub(super) async fn search(
        &mut self,
        runs: &mut R,
        bounds: &Bounds,
    ) -> Result<(), Halt<R::Stop>> {
        for length in 1..=bounds.depth {
            let mut picks = Exhaustive::new(runs.reorders());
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
                ran.map_err(|stop| {
                    Halt::Stopped(StoppedAt {
                        stop,
                        origin: SearchOrigin::Exhaustive,
                        out_of_order,
                    })
                })?;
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
                let finding = if R::SHRINKS && finding.picked > 0 && self.improves(&finding) {
                    let picked = &picks.picked[..finding.picked];
                    self.shrink(runs, picked, finding, walk).await?
                } else {
                    finding
                };
                self.keep(finding, Found::Walk { walk, commands });
            }
            let out_of_order = picks.out_of_order();
            ran.map_err(|stop| {
                Halt::Stopped(StoppedAt { stop, origin: SearchOrigin::Walk(walk), out_of_order })
            })?;
        }
        Ok(())
    }

    /// Run one explicit trace (without searching), catching panics and keeping
    /// every finding it breaks.
    pub(super) async fn run_trace(&mut self, runs: &mut R) -> Result<(), StoppedAt<R::Stop>> {
        let mut picks = Replay::new(&[]);
        self.sequences += 1;
        let (findings, ran) = self
            .run_one(runs, &mut picks, async |runs, picks, done| runs.run_trace(picks, done).await)
            .await;
        let out_of_order = picks.out_of_order();
        for finding in findings {
            self.keep(finding, Found::Searched);
        }
        ran.map_err(|stop| StoppedAt { stop, origin: SearchOrigin::Exhaustive, out_of_order })
    }

    /// Run one sequence, catching a panic in the code it runs: what it
    /// broke, and whether the search goes on.
    async fn sequence(
        &mut self,
        runs: &mut R,
        length: usize,
        picks: &mut dyn Picker,
    ) -> (Vec<FindingOf<R>>, Result<(), R::Stop>) {
        self.run_one(runs, picks, async |runs, picks, done| runs.run(length, picks, done).await)
            .await
    }

    async fn run_one(
        &mut self,
        runs: &mut R,
        picks: &mut dyn Picker,
        exec: impl AsyncFnOnce(&mut R, &mut dyn Picker, &mut Done<R>) -> Result<(), R::Stop>,
    ) -> (Vec<FindingOf<R>>, Result<(), R::Stop>) {
        let mut done = Done {
            trace: Vec::new(),
            doing: None,
            findings: Vec::new(),
            looked: FastMap::default(),
        };
        let ran = unwinding(exec(runs, picks, &mut done)).await;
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
        (self.kept.get(&finding.property)).is_none_or(|(kept, _)| kept.picked > self.searched + 1)
    }

    /// Leave out what of `picks` the finding does not need: halves, then
    /// quarters, ... then one command at a time, keeping each cut after which
    /// the property still breaks, until no single command can go.
    async fn shrink(
        &mut self,
        runs: &mut R,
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
                let mut replay = Replay::new(&candidate);
                let (found, ran) = self.sequence(runs, candidate.len(), &mut replay).await;
                ran.map_err(|stop| {
                    Halt::Stopped(StoppedAt {
                        stop,
                        origin: SearchOrigin::Walk(walk),
                        out_of_order: false,
                    })
                })?;
                match found.into_iter().find(|finding| finding.property == property) {
                    Some(finding) => {
                        best = (candidate[..finding.picked].to_vec(), finding);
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
        let Finding { property, length, picked, detail, shown, out_of_order } = finding;
        let kept = Kept { length, picked, detail, shown, out_of_order };
        match self.kept.entry(property) {
            Entry::Vacant(slot) => {
                slot.insert((kept, found));
            }
            Entry::Occupied(mut slot) => {
                if kept.length < slot.get().0.length {
                    slot.insert((kept, found));
                }
            }
        }
    }
}

/// Poll `run`, catching a panic: the payload it panicked with. What `run`
/// left behind when it panicked is dropped inside the catch too (a runtime's
/// releases run as it is dropped), so a second panic there is caught as well.
pub(crate) async fn unwinding<T>(run: impl Future<Output = T>) -> Result<T, Box<dyn Any + Send>> {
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
