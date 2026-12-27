//! A verification of a model: every sequence of a few commands, then random
//! walks, each on a runtime of its own, keeping the shortest sequence found
//! that breaks each rule. A property every model keeps, broken, stops it.

mod setup;

use setup::Marking;

use crate::Timestamp;
use crate::runtime::{Inner, Runtime, Wiring, settle};
use crate::story::{Outcome, Sending};
use std::rc::Rc;

use super::builder::LockSetting;
use super::report::Ran;
use super::rules::{failures, stopped, trace_failures};
use super::search::{Done, Finding, Halt, NO_COMMANDS, Picker, Runs, Tally, Verifiable};
use super::trace::{Delivery, Did, SendOutcome, Stopped, Traced, length};
use super::{
    Action, BuiltinRule, LockMode, NotVerified, OfModel, RepeatedCall, Report, RuleId, RuleKind,
    lock,
};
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
        let mut runs = ModelRuns {
            of: &verify.of,
            preamble: &verify.preamble,
            actions: &verify.actions,
            wiring: verify.wiring(),
            repeated: Vec::new(),
        };
        if undone.is_empty() {
            match tally.search(&mut runs, &verify.bounds).await {
                Ok(()) => {}
                Err(Halt::Budget(why)) => undone.push(why),
                Err(Halt::Stopped(stopped_at)) => halted = Some(stopped_at),
            }
        }
        let repeated = runs.repeated;

        let rules = verify.rules(&tally);
        let of = &verify.of;
        let model = &of.config.model.0;
        let mut relocked = Vec::new();
        if let LockSetting::Enabled { file, mode } = &of.lock {
            let mode = mode.unwrap_or_else(LockMode::from_env);
            let locked = lock::locking(file, mode, model);
            undone.extend(locked.reasons);
            relocked = locked.relocked;
        }
        let report = Report {
            rules,
            sequences: tally.sequences,
            stopped: halted.map(|stopped_at| stopped(stopped_at, tally.sequences)),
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
        let undone = verify.unrunnable_for(actions, false);
        let mut tally = Tally::default();
        let mut halted = None;
        let mut runs = ModelRuns {
            of: &verify.of,
            preamble: &verify.preamble,
            actions,
            wiring: verify.wiring(),
            repeated: Vec::new(),
        };
        if undone.is_empty()
            && let Err(stopped_at) = tally.run_trace(&mut runs).await
        {
            halted = Some(stopped_at);
        }
        let repeated = runs.repeated;
        let rules = verify.rules(&tally);
        let of = &verify.of;
        let report = Report {
            rules,
            sequences: tally.sequences,
            stopped: halted.map(|stopped_at| stopped(stopped_at, tally.sequences)),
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
    preamble: &'v [Action],
    actions: &'v [Action],
    wiring: Rc<Wiring>,
    /// Each external call a policy made handling its event again, in every sequence so far.
    repeated: Vec<RepeatedCall>,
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
        &mut self,
        length: usize,
        picks: &mut dyn Picker,
        done: &mut Done<Self>,
    ) -> Result<(), Stopped> {
        let mut run = self.start_traced()?;
        let result = self.steps(&mut run, length, picks, done).await;
        self.finish_traced(&run, done);
        result
    }

    async fn run_trace(
        &mut self,
        picks: &mut dyn Picker,
        done: &mut Done<Self>,
    ) -> Result<(), Stopped> {
        let mut run = self.start_traced()?;
        let result = self.step_sequence(&mut run, self.actions, picks, done).await;
        self.finish_traced(&run, done);
        result
    }

    /// A panic in the model's code (an overflow, say) ends the sequence: it
    /// breaks [`BuiltinRule::NeverDies`], as upstream's `Verify` finds the
    /// real code failing on a sequence, with the command being sent when it
    /// died, if one was.
    fn died(&self, done: &mut Done<Self>, defect: String) -> Result<(), Stopped> {
        let did = match done.doing.take() {
            Some(sending) => Did::DiedSending { sending, defect: defect.clone() },
            None => Did::Died { defect: defect.clone() },
        };
        done.trace.push(did);
        Err(Stopped::new(BuiltinRule::NeverDies, defect, &done.trace))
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
            picked: 0,
            detail: detail(),
            shown: self.trace.clone(),
            out_of_order: false,
        });
    }
}

impl ModelRuns<'_> {
    fn start_traced(&self) -> Result<Traced, Stopped> {
        Traced::new(self.of.config.model.0.clone(), self.wiring.clone())
            .map_err(|error| Stopped::new(BuiltinRule::Settles, error.to_string(), &[]))
    }

    fn finish_traced(&mut self, run: &Traced, done: &mut Done<Self>) {
        let inner = run.runtime().state();
        for (rule, seen) in &inner.seen {
            done.look_times(Looked::Held(rule.clone()), *seen);
        }
        for call in &inner.repeated {
            if !self.repeated.contains(call) {
                self.repeated.push(call.clone());
            }
        }
    }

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
                return Err(Stopped::new(BuiltinRule::Settles, detail.to_string(), trace));
            }
            let mut inner = rt.state_mut();
            let Some(call) = inner.calls.pop_front() else {
                return Ok(());
            };
            let delivery = if (inner.tasks.get(&call.how.task))
                .is_some_and(|task| task.key.redelivered().is_some())
            {
                Delivery::Redelivered
            } else {
                Delivery::Initial
            };
            let Some(answers) =
                (self.of.answers).get(&call.operation.key).filter(|answers| !answers.is_empty())
            else {
                return Err(Stopped::new(
                    BuiltinRule::AnswersEveryCall,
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
                delivery,
            });
            inner.call_answers.insert(call.how.id, answer.clone().into());
            inner.wake(call.how.task);
        }
        Err(Stopped::new(BuiltinRule::Settles, "it keeps calling external systems", trace))
    }

    fn record_and_inspect(&self, run: &mut Traced, done: &mut Done<Self>) -> Result<(), Stopped> {
        let (mut inner, now) = run.record_and_state_mut(&mut done.trace);
        self.inspect_inner(&mut inner, now, done, false)
    }

    /// Hold the model, settled, against its rules: each rule it breaks is
    /// kept with the sequence so far, and the sequence goes on. A saga that
    /// died stops the search.
    fn inspect_inner(
        &self,
        inner: &mut Inner,
        now: Timestamp,
        done: &mut Done<Self>,
        at_rest: bool,
    ) -> Result<(), Stopped> {
        for violation in std::mem::take(&mut inner.violations) {
            done.broke(&violation.rule, || violation.detail);
        }
        if let Some(death) = inner.deaths.first() {
            return Err(Stopped::new(
                BuiltinRule::NoSagaDies,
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
            match rule.holds_in(model, inner, now) {
                Ok(true) => {}
                Ok(false) => done.broke(&rule.id, || rule.unheld().to_string()),
                Err(misread) => return self.died(done, misread.to_string()),
            }
        }
        for rule in model.rules(RuleKind::Sometimes) {
            match rule.holds_in(model, inner, now) {
                Ok(true) => done.look(Looked::Reached(rule.id.clone())),
                Ok(false) => {}
                Err(misread) => return self.died(done, misread.to_string()),
            }
        }
        Ok(())
    }

    async fn step_sequence(
        &self,
        run: &mut Traced,
        actions: &[Action],
        picks: &mut dyn Picker,
        done: &mut Done<Self>,
    ) -> Result<(), Stopped> {
        let mut carried = Vec::new();
        self.run_baseline(run, &mut carried, done).await?;
        let base = self.preamble.len();
        for (n, action) in actions.iter().enumerate() {
            self.send_action(run, base + n, action, &mut carried, picks, done).await?;
        }
        self.finish_scheduled(run, picks, done).await
    }

    async fn steps(
        &self,
        run: &mut Traced,
        length: usize,
        picks: &mut dyn Picker,
        done: &mut Done<Self>,
    ) -> Result<(), Stopped> {
        let mut carried = Vec::new();
        self.run_baseline(run, &mut carried, done).await?;
        let base = self.preamble.len();
        for n in 0..length {
            let action = &self.actions[picks.pick(self.actions.len())];
            self.send_action(run, base + n, action, &mut carried, picks, done).await?;
        }
        self.finish_scheduled(run, picks, done).await
    }

    async fn send_action(
        &self,
        run: &mut Traced,
        n: usize,
        Action { sending, at }: &Action,
        carried: &mut Vec<super::contexts::Pick>,
        picks: &mut dyn Picker,
        done: &mut Done<Self>,
    ) -> Result<(), Stopped> {
        if let Some(at) = at {
            self.clock(run, *at, picks, done).await?;
        }
        let model = &self.of.config.model.0;
        let declared = model.context_of(&sending.key);
        let services = self.of.contexts.pick(declared, carried, picks, &mut done.trace);
        let sent = {
            let _guard = done.enter(sending.clone());
            (sending.send(run.runtime(), &format!("verify:{}", n + 1), &services))
                .map_err(|undecided| undecided.to_string())
                .and_then(|sent| sent.map_err(|reused| reused.to_string()))
        };
        match sent {
            Ok(Outcome::Accepted(_)) => {
                done.trace
                    .push(Did::Sent { sending: sending.clone(), outcome: SendOutcome::Accepted });
            }
            Ok(Outcome::Rejected(rejection)) => {
                done.trace.push(Did::Sent {
                    sending: sending.clone(),
                    outcome: SendOutcome::Rejected(rejection),
                });
            }
            Err(detail) => {
                // The story ends with the command that broke the rule: sent
                // again, it fails the same way. A host callback's fault halts
                // the run: the model did not settle, whatever the command was.
                done.trace
                    .push(Did::Sent { sending: sending.clone(), outcome: SendOutcome::Accepted });
                let rule = if run.runtime().has_fault() {
                    BuiltinRule::Settles
                } else {
                    BuiltinRule::DefinesEveryCommand
                };
                return Err(Stopped::new(rule, detail, &done.trace));
            }
        }
        let settled = self.quiesce(run.runtime(), picks, &mut done.trace).await;
        // A rule a commit broke is kept, whatever else went wrong after it.
        self.record_and_inspect(run, done)?;
        settled
    }

    async fn finish_scheduled(
        &self,
        run: &mut Traced,
        picks: &mut dyn Picker,
        done: &mut Done<Self>,
    ) -> Result<(), Stopped> {
        let mut at_rest = false;
        for _ in 0..1000 {
            let at = {
                let rt = run.runtime();
                let mut inner = rt.state_mut();
                let Some(due) = inner.next_due() else {
                    at_rest = true;
                    break;
                };
                let at = rt.now().max(due);
                inner.set_clock(rt, at);
                at
            };
            done.trace.push(Did::Clock(at));
            let settled = self.quiesce(run.runtime(), picks, &mut done.trace).await;
            self.record_and_inspect(run, done)?;
            settled?;
        }
        let rt = run.runtime();
        let mut inner = rt.state_mut();
        if !at_rest && inner.next_due().is_some() {
            return Err(Stopped::new(
                BuiltinRule::ComesToRest,
                "it still schedules work after 1000 moves of the clock",
                &done.trace,
            ));
        }
        self.inspect_inner(&mut inner, rt.now(), done, true)
    }

    /// Move the clock to `at`, as a story's `.clock(..)` step does, and let
    /// what falls due by then run. A time it is already past stays behind it.
    async fn clock(
        &self,
        run: &mut Traced,
        at: Timestamp,
        picks: &mut dyn Picker,
        done: &mut Done<Self>,
    ) -> Result<(), Stopped> {
        {
            let rt = run.runtime();
            if at <= rt.now() {
                return Ok(());
            }
            rt.state_mut().set_clock(rt, at);
        }
        done.trace.push(Did::Clock(at));
        let settled = self.quiesce(run.runtime(), picks, &mut done.trace).await;
        self.record_and_inspect(run, done)?;
        settled
    }
}
