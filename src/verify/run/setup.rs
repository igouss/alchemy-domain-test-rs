use crate::Verify;
use crate::runtime::{Access, Holding, Ready, Rules, Scheduler, Unbuilt, Unit, Wiring, refusal};
use crate::telemetry::Instruments;
use crate::verify::Action;
use crate::verify::contexts::Declared;
use crate::verify::search::Picker;
use crate::verify::trace::Did;
use std::rc::Rc;

impl Verify {
    /// How every sequence's runtime is wired: as the story is, but every
    /// commit is held to its aggregate's rules, whatever the story enforces,
    /// no batch is held past what set it off, and a verification records no
    /// telemetry.
    pub(super) fn wiring(&self) -> Rc<Wiring> {
        let mut wiring = Wiring::clone(&self.of.config.wiring);
        wiring.rules = Rules { held: true, enforced: false };
        wiring.holding = Holding::Cascade;
        wiring.instruments = Instruments::default();
        wiring.redeliver = self.of.faults.redeliver;
        Rc::new(wiring)
    }

    /// Why no sequence can run. A model its handlers refuse is one upstream's
    /// Layer would not build.
    pub(super) fn unrunnable(&self) -> Vec<String> {
        self.unrunnable_for(&self.actions, true)
    }

    pub(super) fn unrunnable_for(&self, actions: &[Action], check_undeclared: bool) -> Vec<String> {
        let model = &self.of.config.model.0;
        let refused = match refusal(model) {
            Err(Unbuilt::Refused(refused)) => Some(refused.to_string()),
            _ => None,
        };
        let undecided = actions.iter().filter_map(|action| {
            model.command(&action.sending.key).err().map(|problem| problem.to_string())
        });
        let commands: Vec<Declared<'_>> = (actions.iter())
            .map(|action| (&action.sending.key.name, model.context_of(&action.sending.key)))
            .collect();
        let contexts = &self.of.contexts;
        let unprovided = contexts.unprovided(&commands);
        let undeclared = if check_undeclared { contexts.undeclared(&commands) } else { Vec::new() };
        refused.into_iter().chain(undecided).chain(unprovided).chain(undeclared).collect()
    }
}

/// The picks of a sequence as its scheduler, marking in its trace where a policy handled its
/// event again, and whether that wrote events.
pub(super) struct Marking<'a> {
    pub(super) picks: &'a mut dyn Picker,
    pub(super) trace: &'a mut Vec<Did>,
}

impl Scheduler for Marking<'_> {
    fn choose(&mut self, ready: &[Ready]) -> usize {
        self.picks.choose(ready)
    }

    fn tracks_access(&self) -> bool {
        self.picks.tracks_access()
    }

    fn ran(&mut self, unit: &Unit, access: Access) {
        if let Some(policy) = unit.task.redelivered() {
            let wrote = access.writes_events();
            let marked = self.trace.iter_mut().find_map(|did| match did {
                Did::Redelivered { task, changed, .. } if *task == unit.task => Some(changed),
                _ => None,
            });
            match marked {
                Some(changed) => *changed |= wrote,
                None => self.trace.push(Did::Redelivered {
                    policy: policy.clone(),
                    task: unit.task.clone(),
                    changed: wrote,
                }),
            }
        }
        self.picks.ran(unit, access);
    }
}
