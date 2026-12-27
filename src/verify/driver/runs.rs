//! A driver verification's sequences: the system, its reference if it has
//! one, and the properties each sequence is held to.

use crate::context::ContextKey;
use crate::driver::Driver;
use crate::story::ScriptStep;

use super::super::contexts::{Contexts, Declared, Pick};
use super::super::search::{Bounds, Halt, NO_COMMANDS, Tally};
use super::super::{Action, Answered, NotVerified, Report};
use super::report::{failures, report};
use super::{Claim, NoReference, Probed, WithReference};

/// The most request contexts a story provides as one value: a tuple of four.
const MOST_CARRIED: usize = 4;

/// The reference a driver verification compares the system with, if it has one:
/// [`NoReference`], or [`WithReference`].
pub(crate) trait Compared<D> {
    type Driver: Driver;
    fn compared(&self) -> Option<(&Self::Driver, &[Probed])>;
}

impl<D: Driver> Compared<D> for NoReference {
    type Driver = D;
    fn compared(&self) -> Option<(&D, &[Probed])> {
        None
    }
}

impl<D, R: Driver> Compared<D> for WithReference<'_, R> {
    type Driver = R;
    fn compared(&self) -> Option<(&R, &[Probed])> {
        Some((self.driver, &self.probes))
    }
}

/// Each property a driver verification holds the system (and its reference) to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum DriverProperty {
    /// The invariant at this index in `invariants`.
    Invariant(usize),
    /// No command, query, or clock move ends in a defect or panic on the system.
    SystemNeverDies,
    /// The system answers every command and probe query as its reference does.
    Conforms,
    /// No command, query, or clock move ends in a defect or panic on the reference.
    ReferenceNeverDies,
}

/// The validated sequences a driver verification runs, each on fresh sessions
/// of the system and its reference.
pub(super) struct DriverRuns<'s, D, R> {
    pub(super) system: &'s D,
    pub(super) reference: Option<&'s R>,
    pub(super) probes: &'s [Probed],
    pub(super) preamble: &'s [Action],
    pub(super) actions: &'s [Action],
    pub(super) contexts: &'s Contexts,
    pub(super) invariants: &'s [Claim],
    pub(super) preamble_acts: Vec<Act>,
    /// What a sequence picks among: each action, once per way to send it.
    pub(super) acts: Vec<Act>,
    /// What a sequence carries before its first command: a value of each context.
    pub(super) provided: Vec<Pick>,
}

/// An action, and the value of each request context its command declares
/// that it is sent with.
pub(super) struct Act {
    pub(super) action: usize,
    pub(super) picks: Vec<Pick>,
}

/// How a finding shows its sequence: the steps of the story that breaks the
/// property again, and for a divergence, what each side answered.
pub(super) enum Shown {
    Story(Vec<ScriptStep>),
    Diverged { steps: Vec<ScriptStep>, answered: Answered },
}

impl<'s, D: Driver, R: Driver> DriverRuns<'s, D, R> {
    /// Validate inputs and construct a runnable `DriverRuns`, or return every
    /// reason no sequence can run.
    pub(super) fn prepare(
        system: &'s D,
        reference: Option<(&'s R, &'s [Probed])>,
        preamble: &'s [Action],
        actions: &'s [Action],
        contexts: &'s Contexts,
        invariants: &'s [Claim],
        require_actions: bool,
    ) -> Result<DriverRuns<'s, D, R>, Vec<String>> {
        if require_actions && actions.is_empty() {
            return Err(vec![NO_COMMANDS.to_string()]);
        }
        let pre_declares: Vec<Vec<ContextKey>> =
            preamble.iter().map(|action| system.declares(&action.sending.key)).collect();
        let declares: Vec<Vec<ContextKey>> =
            actions.iter().map(|action| system.declares(&action.sending.key)).collect();
        let commands: Vec<Declared<'_>> = preamble
            .iter()
            .zip(&pre_declares)
            .chain(actions.iter().zip(&declares))
            .map(|(action, declared)| (action.sending.key.name(), declared.as_slice()))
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
        if !unrunnable.is_empty() {
            return Err(unrunnable);
        }
        let preamble_acts = pre_declares
            .iter()
            .enumerate()
            .map(|(action, declared)| Act {
                action,
                picks: contexts.ways(declared).into_iter().next().unwrap_or_default(),
            })
            .collect();
        let acts = (declares.iter().enumerate())
            .flat_map(|(action, declared)| {
                contexts.ways(declared).into_iter().map(move |picks| Act { action, picks })
            })
            .collect();
        let (reference, probes) = match reference {
            Some((driver, probes)) => (Some(driver), probes),
            None => (None, &[][..]),
        };
        Ok(DriverRuns {
            system,
            reference,
            probes,
            preamble,
            actions,
            contexts,
            invariants,
            preamble_acts,
            acts,
            provided,
        })
    }

    pub(super) async fn verify(
        system: &'s D,
        reference: Option<(&'s R, &'s [Probed])>,
        preamble: &'s [Action],
        actions: &'s [Action],
        contexts: &'s Contexts,
        invariants: &'s [Claim],
        bounds: &Bounds,
    ) -> Result<Report, NotVerified> {
        let has_reference = reference.is_some();
        let mut tally = Tally::default();
        let mut undone = Vec::new();
        match Self::prepare(system, reference, preamble, actions, contexts, invariants, true) {
            Ok(mut runs) => match tally.search(&mut runs, bounds).await {
                Ok(()) => {}
                Err(Halt::Budget(why)) => undone.push(why),
                Err(Halt::Stopped(stopped_at)) => undone.push(stopped_at.stop.to_string()),
            },
            Err(reasons) => undone = reasons,
        }
        let report = report(invariants, has_reference, tally, bounds);
        NotVerified::unless(failures(&report, undone), report)
    }

    pub(super) async fn verify_trace(
        system: &'s D,
        reference: Option<(&'s R, &'s [Probed])>,
        preamble: &'s [Action],
        actions: &'s [Action],
        contexts: &'s Contexts,
        invariants: &'s [Claim],
        bounds: &Bounds,
    ) -> Result<Report, NotVerified> {
        let has_reference = reference.is_some();
        let mut tally = Tally::default();
        let mut undone = Vec::new();
        match Self::prepare(system, reference, preamble, actions, contexts, invariants, false) {
            Ok(mut runs) => {
                if let Err(stopped_at) = tally.run_trace(&mut runs).await {
                    undone.push(stopped_at.stop.to_string());
                }
            }
            Err(reasons) => undone = reasons,
        }
        let report = report(invariants, has_reference, tally, bounds);
        NotVerified::unless(failures(&report, undone), report)
    }
}
