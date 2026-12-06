//! A driver verification's sequences: the system, its reference if it has
//! one, and the properties each sequence is held to.

use crate::driver::Driver;
use crate::model::Services;
use crate::spec::dyn_spec::DynSpec;
use crate::spec::step::SpecStep;

use super::super::search::{Bounds, Halt, NO_COMMANDS, Tally};
use super::super::{Action, NotVerified};
use super::report::{Answered, DriverReport, Property, failures};
use super::{Claim, NoReference, Probed, Reference};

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
    pub(super) provided: &'s DynSpec,
    pub(super) invariants: &'s [Claim],
    /// The services provided, given to every command and query.
    pub(super) services: Services,
    /// What it looks for, each a finding's `property` by its place here:
    /// the invariants, in the order given, then the system never dies, then
    /// with a reference, it conforms and the reference never dies.
    properties: Vec<Property>,
}

/// How a finding shows its sequence: the spec that breaks the property
/// again, and for a divergence, what each side answered.
pub(super) struct Shown {
    pub(super) spec: DynSpec,
    pub(super) answered: Option<Answered>,
}

impl<'s, D: Driver, R: Driver> DriverRuns<'s, D, R> {
    pub(super) fn new(
        system: &'s D,
        compared: Option<&'s Reference<'s, R>>,
        actions: &'s [Action],
        provided: &'s DynSpec,
        invariants: &'s [Claim],
    ) -> DriverRuns<'s, D, R> {
        let mut services = Services::default();
        for step in &provided.steps {
            if let SpecStep::Provide { key, value, .. } = step {
                services.insert(key.clone(), value.clone());
            }
        }
        let reference = compared.map(|compared| compared.driver);
        let claims = invariants
            .iter()
            .map(|claim| Property::Invariant(claim.name.clone()));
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
            provided,
            invariants,
            services,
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
        } else if let Err(Halt::Budget(why) | Halt::Stopped(why)) = tally.search(self, bounds).await
        {
            undone.push(why);
        }
        let report = DriverReport::new(&self.properties, tally, bounds);
        NotVerified::unless(failures(&report, undone), report)
    }
}
