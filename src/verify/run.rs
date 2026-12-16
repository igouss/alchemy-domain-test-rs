//! A verification of a model: every sequence of a few commands, then random
//! walks, each on a runtime of its own, keeping the shortest sequence found
//! that breaks each rule. A property every model keeps, broken, stops it.

mod setup;

use setup::Marking;

use crate::runtime::{Moment, Runtime, Shared, Wiring, settle};
use crate::story::{Outcome, Sending};
use std::cell::RefCell;
use std::rc::Rc;

use super::report::Ran;
use super::rules::{failures, stopped, trace_failures};
use super::search::{Done, Finding, Halt, NO_COMMANDS, Picker, Runs, Tally, Verifiable};
use super::trace::{Did, Stopped, Traced, length};
use super::{Action, LockMode, NotVerified, OfModel, RepeatedCall, Report, RuleId, RuleKind, lock};
use crate::Verify;

impl Verifiable for OfModel {
    async fn verify(verify: Verify<OfModel>) -> Result<Report, NotVerified> {
        let mut undone: Vec<String> = Vec::new();
        if verify.actions.is_empty() {
            undone.push(NO_COMMANDS.to_string());
        }
        undone.extend(verify.unrunnable());
        let mut tally = Tally::default();
        let mut halted = None;
        let runs = ModelRuns {
            of: &verify.of,
            actions: &verify.actions,
            wiring: verify.wiring(),
            repeated: RefCell::default(),
        };
        if undone.is_empty() {
            match tally.search(&runs, &verify.bounds).await {
                Ok(()) => {}
                Err(Halt::Budget(why)) => undone.push(why),
                Err(Halt::Stopped { stop, walk, out_of_order }) => {
                    halted = Some((stop, walk, out_of_order));
                }
            }
        }
        let repeated = runs.repeated.take();

        let rules = verify.rules(&tally);
        let of = &verify.of;
        let model = &of.config.model.0;
        let mut relocked = Vec::new();
        if let Some(file) = &of.lock {
            let mode = of.lock_mode.unwrap_or_else(LockMode::from_env);
            let locked = lock::locking(file, mode, model);
            undone.extend(locked.reasons);
            relocked = locked.relocked;
        }
        let report = Report {
            rules,
            sequences: tally.sequences,
            stopped: halted.map(|(stop, walk, out_of_order)| {
                stopped(stop, walk, out_of_order, tally.sequences)
            }),
            ran: Ran::Model {
                relocked,
                faults: if tally.sequences == 0 { Vec::new() } else { of.faults.on() },
                repeated,
            },
        };
        NotVerified::unless(failures(&report, undone), report)
    }

    async fn verify_trace(
        verify: &Verify<OfModel>,
        actions: &[Action],
    ) -> Result<Report, NotVerified> {
        let mut undone = verify.unrunnable_for(actions, false);
        let mut tally = Tally::default();
        let mut halted = None;
        let runs = ModelRuns {
            of: &verify.of,
            actions,
            wiring: verify.wiring(),
            repeated: RefCell::default(),
        };
        if undone.is_empty() {
            match tally.run_trace(&runs).await {
                Ok(()) => {}
                Err(Halt::Budget(why)) => undone.push(why),
                Err(Halt::Stopped { stop, walk, out_of_order }) => {
                    halted = Some((stop, walk, out_of_order));
                }
            }
        }
        let repeated = runs.repeated.take();
        let rules = verify.rules(&tally);
        let of = &verify.of;
        let report = Report {
            rules,
            sequences: tally.sequences,
            stopped: halted.map(|(stop, walk, out_of_order)| {
                stopped(stop, walk, out_of_order, tally.sequences)
            }),
            ran: Ran::Model {
                relocked: Vec::new(),
                faults: if tally.sequences == 0 { Vec::new() } else { of.faults.on() },
                repeated,
            },
        };
        NotVerified::unless(trace_failures(&report, undone), report)
    }
}

/// The sequences a model's verification runs, each on a new runtime.
pub(super) struct ModelRuns<'v> {
    of: &'v OfModel,
    actions: &'v [Action],
    wiring: Rc<Wiring>,
    /// Each external call a policy made handling its event again, in every sequence so far.
    repeated: RefCell<Vec<RepeatedCall>>,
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

    fn reorders(&self) -> bool {
        self.of.faults.reorder
    }

    async fn run(
        &self,
        length: usize,
        picks: &mut dyn Picker,
        done: &mut Done<Self>,
    ) -> Result<(), Stopped> {
        let run = Traced::new(self.of.config.model.0.clone(), self.wiring.clone())
            .map_err(|error| Stopped::new(RuleKind::Settles, error.to_string(), &[]))?;
        let result = self.steps(&run, length, picks, done).await;
        let inner = run.runtime().state();
        for (rule, seen) in &inner.seen {
            done.look_times(Looked::Held(rule.clone()), *seen);
        }
        let mut repeated = self.repeated.borrow_mut();
        for call in &inner.repeated {
            if !repeated.contains(call) {
                repeated.push(call.clone());
            }
        }
        result
    }

    async fn run_trace(
        &self,
        picks: &mut dyn Picker,
        done: &mut Done<Self>,
    ) -> Result<(), Stopped> {
        self.run_actions(self.actions, picks, done).await
    }

    /// A panic in the model's code (an overflow, say) ends the sequence: it
    /// breaks [`RuleKind::NeverDies`], as upstream's `Verify` finds the
    /// real code failing on a sequence, with the command being sent when it
    /// died, if one was.
    fn died(&self, done: &mut Done<Self>, defect: String) -> Result<(), Stopped> {
        done.trace.push(Did::Died { sending: done.doing.take(), defect: defect.clone() });
        Err(Stopped::new(RuleKind::NeverDies, defect, &done.trace))
    }
}

impl Done<ModelRuns<'_>> {
    fn broke(&mut self, rule: &RuleId, detail: impl FnOnce() -> String) {
        if self.findings.iter().any(|finding| finding.property == *rule) {
            return;
        }
        self.findings.push(Finding {
            property: rule.clone(),
            length: length(&self.trace),
            detail: detail(),
            shown: self.trace.clone(),
            out_of_order: false,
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
        picks.next_move();
        for _ in 0..1000 {
            if let Err(detail) = settle(rt, &mut Marking { picks: &mut *picks, trace }).await {
                return Err(Stopped::new(RuleKind::Settles, detail.to_string(), trace));
            }
            let mut inner = rt.state_mut();
            let Some(call) = inner.calls.pop_front() else {
                return Ok(());
            };
            let again = (inner.tasks.get(&call.how.task))
                .is_some_and(|task| task.key.redelivered().is_some());
            let Some(answers) =
                (self.of.answers).get(&call.operation.key).filter(|answers| !answers.is_empty())
            else {
                return Err(Stopped::new(
                    RuleKind::AnswersEveryCall,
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
                again,
            });
            *call.how.slot.borrow_mut() = Some(answer.clone().into());
            inner.wake(call.how.task);
        }
        Err(Stopped::new(RuleKind::Settles, "it keeps calling external systems", trace))
    }

    /// Hold the model, settled, against its rules: each rule it breaks is
    /// kept with the sequence so far, and the sequence goes on. A saga that
    /// died stops the search.
    fn inspect(&self, rt: &Shared, done: &mut Done<Self>, at_rest: bool) -> Result<(), Stopped> {
        let violations = std::mem::take(&mut rt.state_mut().violations);
        for violation in violations {
            done.broke(&violation.rule, || violation.detail);
        }
        let inner = rt.state();
        if let Some(death) = inner.deaths.first() {
            return Err(Stopped::new(
                RuleKind::NoSagaDies,
                format!("saga {} run {} died with {}", death.run.saga, death.run.key, death.defect),
                &done.trace,
            ));
        }
        let model = &self.of.config.model.0;
        let kinds: &[RuleKind] = if at_rest {
            &[RuleKind::Eventually]
        } else {
            &[RuleKind::ModelInvariant, RuleKind::Relation]
        };
        for rule in kinds.iter().flat_map(|kind| model.rules(*kind)) {
            done.look(Looked::Held(rule.id.clone()));
            match rule.holds_in(model, &inner) {
                Ok(true) => {}
                Ok(false) => done.broke(&rule.id, || rule.unheld().to_string()),
                Err(misread) => return self.died(done, misread.to_string()),
            }
        }
        for rule in model.rules(RuleKind::Sometimes) {
            match rule.holds_in(model, &inner) {
                Ok(true) => done.look(Looked::Reached(rule.id.clone())),
                Ok(false) => {}
                Err(misread) => return self.died(done, misread.to_string()),
            }
        }
        Ok(())
    }

    async fn run_actions(
        &self,
        actions: &[Action],
        picks: &mut dyn Picker,
        done: &mut Done<Self>,
    ) -> Result<(), Stopped> {
        let run = Traced::new(self.of.config.model.0.clone(), self.wiring.clone())
            .map_err(|error| Stopped::new(RuleKind::Settles, error.to_string(), &[]))?;
        let result = self.step_sequence(&run, actions, picks, done).await;
        let inner = run.runtime().state();
        for (rule, seen) in &inner.seen {
            done.look_times(Looked::Held(rule.clone()), *seen);
        }
        let mut repeated = self.repeated.borrow_mut();
        for call in &inner.repeated {
            if !repeated.contains(call) {
                repeated.push(call.clone());
            }
        }
        result
    }

    async fn step_sequence(
        &self,
        run: &Traced,
        actions: &[Action],
        picks: &mut dyn Picker,
        done: &mut Done<Self>,
    ) -> Result<(), Stopped> {
        let mut carried = Vec::new();
        for (n, action) in actions.iter().enumerate() {
            self.send_action(run, n, action, &mut carried, picks, done).await?;
        }
        self.finish_scheduled(run, picks, done).await
    }

    async fn steps(
        &self,
        run: &Traced,
        length: usize,
        picks: &mut dyn Picker,
        done: &mut Done<Self>,
    ) -> Result<(), Stopped> {
        let mut carried = Vec::new();
        for n in 0..length {
            let action = &self.actions[picks.pick(self.actions.len())];
            self.send_action(run, n, action, &mut carried, picks, done).await?;
        }
        self.finish_scheduled(run, picks, done).await
    }

    async fn send_action(
        &self,
        run: &Traced,
        n: usize,
        Action { sending, at }: &Action,
        carried: &mut Vec<super::contexts::Pick>,
        picks: &mut dyn Picker,
        done: &mut Done<Self>,
    ) -> Result<(), Stopped> {
        let (rt, model) = (run.runtime(), &self.of.config.model.0);
        if let Some(at) = at {
            self.clock(run, Moment::of(*at), picks, done).await?;
        }
        let declared = model.context_of(&sending.key);
        let services = self.of.contexts.pick(declared, carried, picks, &mut done.trace);
        done.doing = Some(sending.clone());
        let sent = (sending.send(rt, &format!("verify:{}", n + 1), &services))
            .map_err(|undecided| undecided.to_string())
            .and_then(|sent| sent.map_err(|reused| reused.to_string()));
        let sent_cmd = done.doing.take().unwrap_or_else(|| sending.clone());
        match sent {
            Ok(Outcome::Accepted(_)) => done.trace.push(Did::Sent(sent_cmd, None)),
            Ok(Outcome::Rejected(rejection)) => {
                done.trace.push(Did::Sent(sent_cmd, Some(rejection)));
            }
            Err(detail) => {
                // The story ends with the command that broke the rule: sent
                // again, it fails the same way. A host callback's fault halts
                // the run: the model did not settle, whatever the command was.
                done.trace.push(Did::Sent(sent_cmd, None));
                let rule = if rt.state().fault.is_some() {
                    RuleKind::Settles
                } else {
                    RuleKind::DefinesEveryCommand
                };
                return Err(Stopped::new(rule, detail, &done.trace));
            }
        }
        let settled = self.quiesce(rt, picks, &mut done.trace).await;
        run.record_commits(&mut done.trace);
        // A rule a commit broke is kept, whatever else went wrong after it.
        self.inspect(rt, done, false)?;
        settled
    }

    async fn finish_scheduled(
        &self,
        run: &Traced,
        picks: &mut dyn Picker,
        done: &mut Done<Self>,
    ) -> Result<(), Stopped> {
        let rt = run.runtime();
        for _ in 0..1000 {
            let Some(due) = rt.state().next_due() else {
                break;
            };
            {
                let mut inner = rt.state_mut();
                let at = inner.now.max(due);
                inner.set_clock(&rt.setup, at);
                done.trace.push(Did::Clock(at));
            }
            let settled = self.quiesce(rt, picks, &mut done.trace).await;
            run.record_commits(&mut done.trace);
            self.inspect(rt, done, false)?;
            settled?;
        }
        if rt.state().next_due().is_some() {
            return Err(Stopped::new(
                RuleKind::ComesToRest,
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
        run: &Traced,
        at: Moment,
        picks: &mut dyn Picker,
        done: &mut Done<Self>,
    ) -> Result<(), Stopped> {
        let rt = run.runtime();
        if at <= rt.now() {
            return Ok(());
        }
        rt.state_mut().set_clock(&rt.setup, at);
        done.trace.push(Did::Clock(at));
        let settled = self.quiesce(rt, picks, &mut done.trace).await;
        run.record_commits(&mut done.trace);
        self.inspect(rt, done, false)?;
        settled
    }
}
