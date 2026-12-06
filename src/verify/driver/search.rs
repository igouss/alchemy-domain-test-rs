//! The search: every sequence of up to `depth` commands, by increasing
//! length, then seeded random walks, each one shrunk before it is kept.

use crate::driver::Driver;
use crate::model::Services;
use crate::spec::dyn_spec::DynSpec;
use crate::spec::step::SpecStep;

use super::super::NotVerified;
use super::super::search::Random;
use super::report::{Answered, Concluded, DriverReport, Found, Property, conclude};
use super::{Probed, Settings};

/// A verification as it runs: the system, its reference if it has one,
/// and what to search with.
pub(super) struct Search<'s, D, R> {
    pub(super) system: &'s D,
    pub(super) reference: Option<&'s R>,
    pub(super) probes: &'s [Probed],
    pub(super) settings: &'s Settings,
    /// The services provided, given to every command and query.
    pub(super) services: Services,
    /// What it looks for, each a finding's `property` by its place here:
    /// the invariants, in the order given, then the system never dies, then
    /// with a reference, it conforms and the reference never dies.
    properties: Vec<Property>,
}

/// A property a sequence broke, and the spec that breaks it again.
pub(super) struct Finding {
    pub(super) property: usize,
    /// How many commands the spec sends.
    pub(super) commands: usize,
    pub(super) detail: String,
    pub(super) answered: Option<Answered>,
    pub(super) spec: DynSpec,
}

/// What the search did so far.
pub(super) struct Tally {
    /// How many times each property was looked at.
    pub(super) looked: Vec<usize>,
    /// The shortest finding kept for each property, and how it was found.
    pub(super) kept: Vec<Option<(Finding, Found)>>,
    /// Sequences of up to `depth` commands run, and walks.
    pub(super) sequences: usize,
    /// The longest length every sequence of which was run.
    pub(super) searched: usize,
    pub(super) walks: usize,
    /// Sequences run to shrink what a walk found.
    pub(super) shrinks: usize,
}

impl<'s, D: Driver, R: Driver> Search<'s, D, R> {
    pub(super) fn new(
        system: &'s D,
        reference: Option<&'s R>,
        probes: &'s [Probed],
        settings: &'s Settings,
    ) -> Search<'s, D, R> {
        let mut services = Services::default();
        for step in &settings.provided.steps {
            if let SpecStep::Provide { key, value, .. } = step {
                services.insert(key.clone(), value.clone());
            }
        }
        let invariants =
            (settings.invariants.iter()).map(|claim| Property::Invariant(claim.name.clone()));
        let compared = [Property::Conforms, Property::ReferenceNeverDies];
        let properties = invariants
            .chain([Property::NeverDies])
            .chain(compared.into_iter().filter(|_| reference.is_some()))
            .collect();
        Search {
            system,
            reference,
            probes,
            settings,
            services,
            properties,
        }
    }

    pub(super) fn never_dies(&self) -> usize {
        self.settings.invariants.len()
    }

    pub(super) fn conforms(&self) -> usize {
        self.settings.invariants.len() + 1
    }

    pub(super) fn reference_never_dies(&self) -> usize {
        self.settings.invariants.len() + 2
    }

    /// Search, and conclude: the report, or how the system is not verified.
    pub(super) async fn run(&self) -> Result<DriverReport, NotVerified<DriverReport>> {
        let mut tally = Tally {
            looked: vec![0; self.properties.len()],
            kept: self.properties.iter().map(|_| None).collect(),
            sequences: 0,
            searched: 0,
            walks: 0,
            shrinks: 0,
        };
        let mut undone = Vec::new();
        if self.settings.actions.is_empty() {
            undone.push(
                "no commands were given: name the commands callers can send with .commands([act(...)])"
                    .to_string(),
            );
        } else if let Err(why) = self.search(&mut tally).await {
            undone.push(why);
        }
        conclude(Concluded {
            properties: &self.properties,
            tally,
            undone,
            walk_length: self.settings.bounds.walk_length,
            seed: self.settings.bounds.seed,
        })
    }

    /// Every sequence of up to `depth` commands, then the walks: `Err` says
    /// what stopped it.
    async fn search(&self, tally: &mut Tally) -> Result<(), String> {
        let settings = self.settings;
        let among = settings.actions.len();
        for length in 1..=settings.bounds.depth {
            let mut picks = vec![0; length];
            loop {
                if tally.sequences >= settings.bounds.budget {
                    return Err(format!(
                        "the budget of {} sequences ran out before every sequence of {} commands was run",
                        settings.bounds.budget, settings.bounds.depth
                    ));
                }
                tally.sequences += 1;
                for finding in self.sequence(&picks, &mut tally.looked).await? {
                    keep(tally, finding, Found::Searched);
                }
                if !next(&mut picks, among) {
                    break;
                }
            }
            tally.searched = length;
        }
        for walk in 0..settings.bounds.walks {
            let random = Random::new(settings.bounds.seed.wrapping_add(walk as u64));
            let picks: Vec<usize> = (0..settings.bounds.walk_length)
                .map(|_| random.below(among))
                .collect();
            tally.sequences += 1;
            tally.walks += 1;
            for finding in self.sequence(&picks, &mut tally.looked).await? {
                // Every sequence up to `depth` commands was run: one found by
                // them, or one command longer, is a shortest one.
                let shortest = tally.searched + 1;
                if let Some((kept, found)) = &tally.kept[finding.property]
                    && (*found == Found::Searched || kept.commands <= shortest)
                {
                    continue;
                }
                let commands = finding.commands;
                let shrunk = self.shrink(&picks[..commands], finding, tally).await?;
                keep(tally, shrunk, Found::Walk { walk, commands });
            }
        }
        Ok(())
    }

    /// Leave out what of `picks` the finding does not need: halves, then
    /// quarters, ... then one command at a time, keeping each cut after which
    /// the property still breaks, until no single command can go.
    async fn shrink(
        &self,
        picks: &[usize],
        found: Finding,
        tally: &mut Tally,
    ) -> Result<Finding, String> {
        let property = found.property;
        let mut best = (picks.to_vec(), found);
        let mut chunk = (best.0.len() / 2).max(1);
        loop {
            let mut start = 0;
            let mut cut = false;
            while start < best.0.len() {
                let end = (start + chunk).min(best.0.len());
                let candidate: Vec<usize> = [&best.0[..start], &best.0[end..]].concat();
                tally.shrinks += 1;
                let found = (self.sequence(&candidate, &mut tally.looked).await?)
                    .into_iter()
                    .find(|finding| finding.property == property);
                match found {
                    Some(finding) => {
                        best = (candidate[..finding.commands].to_vec(), finding);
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
}

/// Keep a finding unless one as short is kept for its property: by
/// increasing length, the first found is a shortest one.
fn keep(tally: &mut Tally, finding: Finding, found: Found) {
    let kept = &mut tally.kept[finding.property];
    if kept
        .as_ref()
        .is_none_or(|(kept, _)| finding.commands < kept.commands)
    {
        *kept = Some((finding, found));
    }
}

/// The next sequence of picks among `among`, as an odometer counts: `false`
/// when every one was run.
fn next(picks: &mut [usize], among: usize) -> bool {
    for pick in picks.iter_mut().rev() {
        *pick += 1;
        if *pick < among {
            return true;
        }
        *pick = 0;
    }
    false
}
