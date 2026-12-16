//! A driver verification's sequences: the system, its reference if it has
//! one, and the properties each sequence is held to.

use crate::context::ContextKey;
use crate::driver::Driver;
use crate::story::ScriptStep;

use super::super::contexts::{Contexts, Declared, Pick};
use super::super::search::{Bounds, Halt, NO_COMMANDS, Tally};
use super::super::{Action, Answered, NotVerified, Report, RuleId, RuleKind};
use super::report::{Property, failures, report};
use super::{Claim, Probed};

/// The most request contexts a story provides as one value: a tuple of four.
const MOST_CARRIED: usize = 4;

/// The reference a driver verification compares the system with, if it has one: `()`, or the
/// reference's driver.
pub trait Compared<D> {
    type Driver: Driver;
    fn compared(&self) -> Option<&Self::Driver>;
}

impl<D: Driver> Compared<D> for () {
    type Driver = D;
    fn compared(&self) -> Option<&D> {
        None
    }
}

impl<D, R: Driver> Compared<D> for &R {
    type Driver = R;
    fn compared(&self) -> Option<&R> {
        Some(*self)
    }
}

/// The sequences a driver verification runs, each on fresh sessions of the
/// system and its reference.
pub(super) struct DriverRuns<'s, D, R> {
    pub(super) system: &'s D,
    pub(super) reference: Option<&'s R>,
    pub(super) probes: &'s [Probed],
    pub(super) actions: &'s [Action],
    pub(super) contexts: &'s Contexts,
    pub(super) invariants: &'s [Claim],
    /// What a sequence picks among: each action, once per way to send it.
    pub(super) acts: Vec<Act>,
    /// What a sequence carries before its first command: a value of each context.
    pub(super) provided: Vec<Pick>,
    /// Why no sequence can run.
    unrunnable: Vec<String>,
    /// What it looks for, each a finding's `property` by its place here:
    /// the invariants, in the order given, then the system never dies, then
    /// with a reference, it conforms and the reference never dies.
    properties: Vec<Property>,
}

/// An action, and the value of each request context its command declares
/// that it is sent with.
pub(super) struct Act {
    pub(super) action: usize,
    pub(super) picks: Vec<Pick>,
}

/// How a finding shows its sequence: the steps of the story that breaks the
/// property again, and for a divergence, what each side answered.
pub(super) struct Shown {
    pub(super) steps: Vec<ScriptStep>,
    pub(super) answered: Option<Answered>,
}

impl<'s, D: Driver, R: Driver> DriverRuns<'s, D, R> {
    pub(super) fn new(
        system: &'s D,
        reference: Option<&'s R>,
        probes: &'s [Probed],
        actions: &'s [Action],
        contexts: &'s Contexts,
        invariants: &'s [Claim],
    ) -> DriverRuns<'s, D, R> {
        let declares: Vec<Vec<ContextKey>> =
            actions.iter().map(|action| system.declares(&action.sending.key)).collect();
        let commands: Vec<Declared<'_>> = (actions.iter().zip(&declares))
            .map(|(action, declared)| (&action.sending.key.name, declared.as_slice()))
            .collect();
        let mut unrunnable = contexts.unprovided(&commands);
        unrunnable.extend(contexts.repeated(&commands));
        let provided = contexts.firsts();
        if provided.len() > MOST_CARRIED {
            unrunnable.push(format!(
                "Verify provides {} request contexts, and a story carries at most {MOST_CARRIED} as one value",
                provided.len()
            ));
        }
        let acts = (declares.iter().enumerate())
            .flat_map(|(action, declared)| {
                contexts.ways(declared).into_iter().map(move |picks| Act { action, picks })
            })
            .collect();
        let claims = (invariants.iter())
            .map(|claim| (Some(RuleId::unowned(claim.name.clone())), RuleKind::Invariant));
        let against = [(None, RuleKind::Conforms), (None, RuleKind::ReferenceNeverDies)];
        let properties = claims
            .chain([(None, RuleKind::SystemNeverDies)])
            .chain(against.into_iter().filter(|_| reference.is_some()))
            .collect();
        DriverRuns {
            system,
            reference,
            probes,
            actions,
            contexts,
            invariants,
            acts,
            provided,
            unrunnable,
            properties,
        }
    }

    pub(super) fn never_dies(&self) -> usize {
        self.invariants.len()
    }

    pub(super) fn conforms(&self) -> usize {
        self.invariants.len() + 1
    }

    pub(super) fn reference_never_dies(&self) -> usize {
        self.invariants.len() + 2
    }

    pub(super) async fn verify(&self, bounds: &Bounds) -> Result<Report, NotVerified> {
        let mut tally = Tally::default();
        let mut undone = Vec::new();
        if self.actions.is_empty() {
            undone.push(NO_COMMANDS.to_string());
        } else if !self.unrunnable.is_empty() {
            undone.extend(self.unrunnable.iter().cloned());
        } else {
            match tally.search(self, bounds).await {
                Ok(()) => {}
                Err(Halt::Budget(why)) => undone.push(why),
                Err(Halt::Stopped { stop, .. }) => undone.push(stop.to_string()),
            }
        }
        let report = report(&self.properties, tally, bounds);
        NotVerified::unless(failures(&report, undone), report)
    }

    pub(super) async fn verify_trace(&self, bounds: &Bounds) -> Result<Report, NotVerified> {
        let mut tally = Tally::default();
        let mut undone = Vec::new();
        if self.unrunnable.is_empty() {
            match tally.run_trace(self).await {
                Ok(()) => {}
                Err(Halt::Budget(why)) => undone.push(why),
                Err(Halt::Stopped { stop, .. }) => undone.push(stop.to_string()),
            }
        } else {
            undone.extend(self.unrunnable.iter().cloned());
        }
        let report = report(&self.properties, tally, bounds);
        NotVerified::unless(failures(&report, undone), report)
    }
}
