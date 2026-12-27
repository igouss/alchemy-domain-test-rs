use crate::Verify;
use crate::runtime::{
    AccessSet, Cause, Holding, Ready, Rules, Scheduler, Unbuilt, Unit, Wiring, refusal,
};
use crate::verify::contexts::{Declared, Pick};
use crate::verify::run::ModelRuns;
use crate::verify::search::{Done, Picker, Replay};
use crate::verify::trace::{Did, Stopped, Traced};
use crate::verify::{Action, BuiltinRule};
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
        wiring.clear_telemetry();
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
        let bad_given =
            self.of.given.iter().filter_map(|seed| match model.aggregate_of(&seed.stream.key) {
                Ok(idx) => model.aggregates[idx].stores(&seed.events).err().map(|e| e.to_string()),
                Err(problem) => Some(problem.to_string()),
            });
        let all: Vec<&Action> = self.preamble.iter().chain(actions.iter()).collect();
        let undecided = all.iter().filter_map(|action| {
            model.command(&action.sending.key).err().map(|problem| problem.to_string())
        });
        let commands: Vec<Declared<'_>> = (all.iter())
            .map(|action| (action.sending.key.name(), model.context_of(&action.sending.key)))
            .collect();
        let contexts = &self.of.contexts;
        let unprovided = contexts.unprovided(&commands);
        let undeclared = if check_undeclared { contexts.undeclared(&commands) } else { Vec::new() };
        refused
            .into_iter()
            .chain(bad_given)
            .chain(undecided)
            .chain(unprovided)
            .chain(undeclared)
            .collect()
    }
}

impl ModelRuns<'_> {
    pub(super) async fn run_baseline(
        &self,
        run: &mut Traced,
        carried: &mut Vec<Pick>,
        done: &mut Done<Self>,
    ) -> Result<(), Stopped> {
        if !self.of.given.is_empty() {
            let model = &self.of.config.model.0;
            let cause = Cause::untraced("given");
            for seed in &self.of.given {
                let Ok(aggregate) = model.aggregate_of(&seed.stream.key) else {
                    return Err(Stopped::new(
                        BuiltinRule::Settles,
                        "unknown aggregate in given",
                        &done.trace,
                    ));
                };
                if let Err(err) = run.runtime().state_mut().commit(
                    run.runtime(),
                    aggregate,
                    seed.stream.stream.key(),
                    &seed.events,
                    &cause,
                ) {
                    return Err(Stopped::new(BuiltinRule::Settles, err.to_string(), &done.trace));
                }
                run.advance_read();
                done.trace.push(Did::Given {
                    stream: seed.stream.stream.clone(),
                    events: seed.events.clone(),
                });
            }
            let mut replay = Replay::new(&[]);
            let settled = self.quiesce(run.runtime(), &mut replay, &mut done.trace).await;
            self.record_and_inspect(run, done)?;
            settled?;
        }
        for (n, action) in self.preamble.iter().enumerate() {
            let mut replay = Replay::new(&[]);
            self.send_action(run, n, action, carried, &mut replay, done).await?;
        }
        Ok(())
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

    fn ran(&mut self, unit: &Unit, access: AccessSet) {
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
