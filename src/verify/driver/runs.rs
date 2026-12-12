//! A driver verification's sequences: the system, its reference if it has
//! one, and the properties each sequence is held to.

use crate::context::ContextKey;
use crate::driver::Driver;
use crate::story::DynStory;

use super::super::contexts::{Contexts, Declared, Pick};
use super::super::search::{Bounds, Halt, NO_COMMANDS, Tally};
use super::super::{Action, NotVerified};
use super::report::{Answered, DriverReport, Property, failures};
use super::{Claim, NoReference, Probed, Reference};

/// The most request contexts a story provides as one value: a tuple of four.
const MOST_CARRIED: usize = 4;

/// The reference a driver verification compares the system with, if it
/// has one, and the queries it asks of both.
pub trait Compared<D> {
    type Driver: Driver;
    fn compared(&self) -> Option<&Reference<'_, Self::Driver>>;
}

impl<D: Driver> Compared<D> for NoReference {
    type Driver = D;
    fn compared(&self) -> Option<&Reference<'_, D>> {
        None
    }
}

impl<D, R: Driver> Compared<D> for Reference<'_, R> {
    type Driver = R;
    fn compared(&self) -> Option<&Reference<'_, R>> {
        Some(self)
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
    /// Why no sequence can run: each request context a command given
    /// declares that no value is given of, each given more than once that
    /// none declares, and more contexts than a story carries as one value.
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

/// How a finding shows its sequence: the story that breaks the property
/// again, and for a divergence, what each side answered.
pub(super) struct Shown {
    pub(super) story: DynStory,
    pub(super) answered: Option<Answered>,
}

impl<'s, D: Driver, R: Driver> DriverRuns<'s, D, R> {
    pub(super) fn new(
        system: &'s D,
        compared: Option<&'s Reference<'s, R>>,
        actions: &'s [Action],
        contexts: &'s Contexts,
        invariants: &'s [Claim],
    ) -> DriverRuns<'s, D, R> {
        let declares: Vec<Option<Vec<ContextKey>>> =
            actions.iter().map(|action| system.declares(&action.sending.key)).collect();
        let commands: Vec<Declared<'_>> = (actions.iter().zip(&declares))
            .filter_map(|(action, declared)| Some((&action.sending.key.name, declared.as_deref()?)))
            .collect();
        let mut unrunnable = contexts.unprovided(&commands);
        let provided = if declares.iter().any(Option::is_some) {
            unrunnable.extend(contexts.repeated(&commands));
            contexts.firsts()
        } else {
            contexts.lasts()
        };
        if provided.len() > MOST_CARRIED {
            unrunnable.push(format!(
                "Verify provides {} request contexts, and a story carries at most {MOST_CARRIED} as one value",
                provided.len()
            ));
        }
        let acts = (declares.iter().enumerate())
            .flat_map(|(action, declared)| {
                let ways = declared
                    .as_ref()
                    .map_or_else(|| vec![Vec::new()], |declared| contexts.ways(declared));
                ways.into_iter().map(move |picks| Act { action, picks })
            })
            .collect();
        let reference = compared.map(|compared| compared.driver);
        let claims = invariants.iter().map(|claim| Property::Invariant(claim.name.clone()));
        let against = [Property::Conforms, Property::ReferenceNeverDies];
        let properties = claims
            .chain([Property::NeverDies])
            .chain(against.into_iter().filter(|_| reference.is_some()))
            .collect();
        DriverRuns {
            system,
            reference,
            probes: compared.map_or(&[], |compared| &compared.probes),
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

    /// Search, and conclude: the report, or how the system is not verified.
    pub(super) async fn verify(
        &self,
        bounds: &Bounds,
    ) -> Result<DriverReport, NotVerified<DriverReport>> {
        let mut tally = Tally::default();
        let mut undone = Vec::new();
        if self.actions.is_empty() {
            undone.push(NO_COMMANDS.to_string());
        } else if !self.unrunnable.is_empty() {
            undone.extend(self.unrunnable.iter().cloned());
        } else if let Err(Halt::Budget(why) | Halt::Stopped(why)) = tally.search(self, bounds).await
        {
            undone.push(why);
        }
        let report = DriverReport::new(&self.properties, tally, bounds);
        NotVerified::unless(failures(&report, undone), report)
    }
}
