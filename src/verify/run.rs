//! A verification of a model: every sequence of a few commands, then random
//! walks, each on a runtime of its own, keeping the shortest sequence found
//! that breaks each rule. A property every model keeps, broken, stops it.

use crate::host::BuildError;
use crate::model::ModelRule;
use crate::runtime::{Moment, Rules, Runtime, Shared, Wiring, new_runtime, refusal, settle};
use crate::story::{Outcome, START, Sending};
use crate::telemetry::Instruments;
use std::cell::Cell;
use std::rc::Rc;

use super::contexts::Declared;
use super::report::failures;
use super::rules::required;
use super::search::{Done, Finding, Halt, NO_COMMANDS, Picker, Runs, Tally, Verifiable};
use super::trace::{Did, length, record_commits};
use super::{
    Action, Deaths, LockMode, ModelProperty, NotVerified, OfModel, Report, RuleId, RuleKind,
    Stopped, Verify, lock,
};

impl Verifiable for OfModel {
    type Report = Report;

    async fn verify(mut verify: Verify<OfModel>) -> Result<Report, NotVerified> {
        let mut undone: Vec<String> = Vec::new();
        if verify.actions.is_empty() {
            undone.push(NO_COMMANDS.to_string());
        }
        let proofs = verify.proofs(&mut undone);
        undone.extend(verify.unrunnable());
        let mut tally = Tally::default();
        let mut stopped = None;
        if undone.is_empty() {
            let runs =
                ModelRuns { of: &verify.of, actions: &verify.actions, wiring: verify.wiring() };
            match tally.search(&runs, &verify.bounds).await {
                Ok(()) => {}
                Err(Halt::Budget(why)) => undone.push(why),
                Err(Halt::Stopped(found)) => stopped = Some(found),
            }
        }

        let rules = verify.rules(&tally, &proofs);
        let of = &verify.of;
        let model = &of.config.model.0;
        for proof in &proofs {
            if model.aggregate(proof.aggregate).is_none() {
                undone.push(format!(
                    "a proof is of {}, which is not an aggregate of the model {}",
                    proof.aggregate, model.name
                ));
            }
            for command in &proof.commands {
                if command.accepted == Some(false) {
                    undone.push(format!(
                        "{}.{} is never accepted: no state the invariants allow lets it record an event",
                        proof.aggregate, command.command
                    ));
                }
                if let (Deaths::Fail, Some(death)) = (of.deaths, &command.dies) {
                    undone.push(format!(
                        "{}.{} dies from a state the rules allow: {}",
                        proof.aggregate, command.command, death.defect
                    ));
                }
            }
        }
        undone.extend(required(&rules, &of.require_proved));
        let mut relocked = Vec::new();
        let mut unread = Vec::new();
        if let Some(file) = &of.lock {
            let mode = of.lock_mode.unwrap_or_else(LockMode::from_env);
            let locked = lock::locking(file, mode, &model.name, &rules, &of.provers);
            undone.extend(locked.reasons);
            relocked = locked.relocked;
            unread = locked.unread;
        }
        let report =
            Report { rules, sequences: tally.sequences, stopped, proofs, relocked, unread };
        NotVerified::unless(failures(&report, &tally.kept, undone), report)
    }
}

impl Verify {
    /// How every sequence's runtime is wired: as the story is, but every
    /// commit is held to its aggregate's rules, whatever the story enforces,
    /// and a verification records no telemetry.
    fn wiring(&self) -> Rc<Wiring> {
        let mut wiring = Wiring::clone(&self.of.config.wiring);
        wiring.rules = Rules::Held;
        wiring.instruments = Instruments::default();
        Rc::new(wiring)
    }

    /// Why no sequence can run: the model its handlers refuse (upstream's
    /// Layer would not build), each command given that nothing in it decides,
    /// each request context a command given declares that no value is given
    /// of, and each value given of a context no command given declares.
    fn unrunnable(&self) -> Vec<String> {
        let model = &self.of.config.model.0;
        let refused = match refusal(model) {
            Err(BuildError::Refused(refused)) => Some(refused.to_string()),
            _ => None,
        };
        let undecided = self.actions.iter().filter_map(|action| {
            model.command(&action.sending.key).err().map(|problem| problem.to_string())
        });
        let commands: Vec<Declared<'_>> = (self.actions.iter())
            .map(|action| (&action.sending.key.name, model.context_of(&action.sending.key)))
            .collect();
        let contexts = &self.of.contexts;
        let unmatched =
            contexts.unprovided(&commands).into_iter().chain(contexts.undeclared(&commands));
        refused.into_iter().chain(undecided).chain(unmatched).collect()
    }
}

/// The sequences a model's verification runs, each on a new runtime.
pub(super) struct ModelRuns<'v> {
    of: &'v OfModel,
    actions: &'v [Action],
    wiring: Rc<Wiring>,
}

/// What a sequence of a model looks at: a rule it held the model to, or a
/// `sometimes` it reached.
#[derive(PartialEq, Eq, Hash)]
pub(super) enum Looked {
    Held(RuleId),
    Reached(RuleId),
}

impl Runs for ModelRuns<'_> {
    type Property = RuleId;
    type Shown = Vec<Did>;
    type Looked = Looked;
    type Did = Did;
    type Doing = Sending;
    type Stop = Stopped;
    /// Upstream's `Verify` reports what a walk finds as it found it.
    const SHRINKS: bool = false;

    async fn run(
        &self,
        length: usize,
        picks: &mut dyn Picker,
        done: &mut Done<Self>,
    ) -> Result<(), Stopped> {
        let rt = new_runtime(self.of.config.model.0.clone(), self.wiring.clone(), START)
            .map_err(|error| Stopped::new(ModelProperty::Settles, error.to_string(), &[]))?;
        let result = self.steps(&rt, length, picks, done).await;
        for (rule, seen) in &rt.state().seen {
            done.look_times(Looked::Held(rule.clone()), *seen);
        }
        result
    }

    /// A panic in the model's code (an overflow, say) ends the sequence: it
    /// breaks [`ModelProperty::NeverDies`], as upstream's `Verify` finds the
    /// real code failing on a sequence, with the command being sent when it
    /// died, if one was.
    fn died(&self, done: &mut Done<Self>, defect: String) -> Result<(), Stopped> {
        done.trace.push(Did::Died { sending: done.doing.take(), defect: defect.clone() });
        Err(Stopped::new(ModelProperty::NeverDies, defect, &done.trace))
    }
}

impl Done<ModelRuns<'_>> {
    /// The sequence so far breaks `rule`.
    fn broke(&mut self, rule: &RuleId, detail: impl Into<String>) {
        self.findings.push(Finding {
            property: rule.clone(),
            length: length(&self.trace),
            detail: detail.into(),
            shown: self.trace.clone(),
        });
    }
}

impl ModelRuns<'_> {
    /// Run the model until it waits for nothing but the clock: settle it, and
    /// answer each call it makes to a stubbed operation.
    async fn quiesce(
        &self,
        rt: &Runtime,
        picks: &mut dyn Picker,
        trace: &mut Vec<Did>,
    ) -> Result<(), Stopped> {
        for _ in 0..1000 {
            if let Err(detail) = settle(rt, picks).await {
                return Err(Stopped::new(ModelProperty::Settles, detail.to_string(), trace));
            }
            let mut inner = rt.state_mut();
            if inner.calls.is_empty() {
                return Ok(());
            }
            let call = inner.calls.remove(0);
            let Some(answers) =
                (self.of.answers).get(&call.operation.key).filter(|answers| !answers.is_empty())
            else {
                return Err(Stopped::new(
                    ModelProperty::AnswersEveryCall,
                    format!(
                        "{} is stubbed and called, and Verify was given no answers for it: add .answers::<Op>([...])",
                        call.operation.full_name()
                    ),
                    trace,
                ));
            };
            let answer = &answers[picks.pick(answers.len())];
            trace.push(Did::Answered {
                operation: call.operation.shown.clone(),
                args: call.args.clone(),
                answer: answer.clone(),
            });
            *call.how.slot.borrow_mut() = Some(answer.clone().into());
            inner.wake(call.how.task);
        }
        Err(Stopped::new(ModelProperty::Settles, "it keeps calling external systems", trace))
    }

    /// Hold the model, settled, against its rules: each rule it breaks is
    /// kept with the sequence so far, and the sequence goes on. A saga that
    /// died stops the search.
    fn inspect(&self, rt: &Shared, done: &mut Done<Self>, at_rest: bool) -> Result<(), Stopped> {
        let violations = std::mem::take(&mut rt.state_mut().violations);
        for violation in violations {
            done.broke(&violation.rule, violation.detail);
        }
        let inner = rt.state();
        if let Some(death) = inner.deaths.first() {
            return Err(Stopped::new(
                ModelProperty::NoSagaDies,
                format!("saga {} run {} died with {}", death.run.saga, death.run.key, death.defect),
                &done.trace,
            ));
        }
        let model = &self.of.config.model.0;
        let misread = Cell::new(None);
        let world = inner.world(model, &misread);
        let holds = |rule: &ModelRule| {
            let held = (rule.holds)(&world);
            match misread.take() {
                Some(why) => {
                    Err(format!("the rule {} read what the model does not hold: {why}", rule.id))
                }
                None => Ok(held),
            }
        };
        let kinds: &[RuleKind] = if at_rest {
            &[RuleKind::Eventually]
        } else {
            &[RuleKind::ModelInvariant, RuleKind::Relation]
        };
        for rule in kinds.iter().flat_map(|kind| model.rules(*kind)) {
            done.look(Looked::Held(rule.id.clone()));
            match holds(rule) {
                Ok(true) => {}
                Ok(false) => {
                    let detail = if at_rest {
                        "it does not hold once everything has run"
                    } else {
                        "it does not hold with nothing left to react"
                    };
                    done.broke(&rule.id, detail);
                }
                Err(defect) => return self.died(done, defect),
            }
        }
        for rule in model.rules(RuleKind::Sometimes) {
            match holds(rule) {
                Ok(true) => done.look(Looked::Reached(rule.id.clone())),
                Ok(false) => {}
                Err(defect) => return self.died(done, defect),
            }
        }
        Ok(())
    }

    async fn steps(
        &self,
        rt: &Runtime,
        length: usize,
        picks: &mut dyn Picker,
        done: &mut Done<Self>,
    ) -> Result<(), Stopped> {
        let model = &self.of.config.model.0;
        let mut provided = Vec::new();
        for n in 0..length {
            let Action { sending, at } = &self.actions[picks.pick(self.actions.len())];
            if let Some(at) = at {
                self.clock(rt, Moment::of(*at), picks, done).await?;
            }
            let declared = model.context_of(&sending.key);
            let services = self.of.contexts.pick(declared, &mut provided, picks, &mut done.trace);
            done.doing = Some(sending.clone());
            let sent = (sending.send(rt, &format!("verify:{}", n + 1), &services))
                .map_err(|undecided| undecided.to_string())
                .and_then(|sent| sent.map_err(|reused| reused.to_string()));
            done.doing = None;
            match sent {
                Ok(Outcome::Accepted(_)) => done.trace.push(Did::Sent(sending.clone(), None)),
                Ok(Outcome::Rejected(rejection)) => {
                    done.trace.push(Did::Sent(sending.clone(), Some(rejection)));
                }
                Err(detail) => {
                    // The story ends with the command that broke the rule: sent
                    // again, it fails the same way. A host callback's fault halts
                    // the run: the model did not settle, whatever the command was.
                    done.trace.push(Did::Sent(sending.clone(), None));
                    let rule = if rt.state().fault.is_some() {
                        ModelProperty::Settles
                    } else {
                        ModelProperty::DefinesEveryCommand
                    };
                    return Err(Stopped::new(rule, detail, &done.trace));
                }
            }
            let settled = self.quiesce(rt, picks, &mut done.trace).await;
            record_commits(&rt.state(), &mut done.trace);
            // A rule a commit broke is kept, whatever else went wrong after it.
            self.inspect(rt, done, false)?;
            settled?;
        }
        for _ in 0..1000 {
            let Some(due) = rt.state().next_due() else {
                break;
            };
            {
                let mut inner = rt.state_mut();
                inner.now = inner.now.max(due);
                done.trace.push(Did::Clock(inner.now));
            }
            let settled = self.quiesce(rt, picks, &mut done.trace).await;
            record_commits(&rt.state(), &mut done.trace);
            self.inspect(rt, done, false)?;
            settled?;
        }
        if rt.state().next_due().is_some() {
            return Err(Stopped::new(
                ModelProperty::ComesToRest,
                "it still schedules work after 1000 moves of the clock",
                &done.trace,
            ));
        }
        self.inspect(rt, done, true)
    }

    /// Move the clock to `at`, as a story's `.clock(..)` step does, and let
    /// what falls due by then run. A time it is already past stays behind it.
    async fn clock(
        &self,
        rt: &Runtime,
        at: Moment,
        picks: &mut dyn Picker,
        done: &mut Done<Self>,
    ) -> Result<(), Stopped> {
        if at <= rt.now() {
            return Ok(());
        }
        rt.state_mut().now = at;
        done.trace.push(Did::Clock(at));
        let settled = self.quiesce(rt, picks, &mut done.trace).await;
        record_commits(&rt.state(), &mut done.trace);
        self.inspect(rt, done, false)?;
        settled
    }
}
