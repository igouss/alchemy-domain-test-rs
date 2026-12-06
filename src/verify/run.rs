//! A verification's run: every sequence of a few commands, then random
//! walks, each on a runtime of its own, keeping the shortest sequence found
//! that breaks each rule. A property every model keeps, broken, stops it.

use crate::runtime::{
    InOrder, Rules, Scheduler, Shared, Unbuilt, Wiring, new_runtime, refusal, settle,
};
use crate::story::{Outcome, START};
use crate::telemetry::Instruments;
use std::any::Any;
use std::cell::RefCell;
use std::future::{Future, poll_fn};
use std::panic::{self, AssertUnwindSafe};
use std::rc::Rc;
use std::task::Poll;

use super::report::{Concluded, conclude};
use super::rules::required;
use super::search::{Did, Done, Exhaustive, Picker, Random, Tally};
use super::{Action, Deaths, LockMode, NotVerified, Report, RuleKind, Stopped, Verify, lock};

impl Verify {
    /// Verify, awaiting whatever the story's adapters await.
    ///
    /// # Errors
    /// The rule a sequence breaks, or what of the check was not done.
    pub async fn run_async(mut self) -> Result<Report, NotVerified> {
        let mut tally = Tally::default();
        let mut stopped: Option<Stopped> = None;
        let mut undone: Vec<String> = Vec::new();
        if self.actions.is_empty() {
            undone.push("no commands were given: name the commands callers can send with .commands([act(...)])".to_string());
        }
        let proofs = self.proofs(&mut undone);
        undone.extend(self.unrunnable());
        if undone.is_empty() {
            'short: for length in 1..=self.depth {
                let mut picks = Exhaustive::default();
                loop {
                    if tally.sequences >= self.budget {
                        undone.push(format!("the budget of {} sequences ran out before every sequence of {} commands was run", self.budget, self.depth));
                        break 'short;
                    }
                    if let Err(found) = self
                        .sequence(length, &mut picks, &RefCell::new(InOrder), &mut tally)
                        .await
                    {
                        stopped = Some(found);
                        break 'short;
                    }
                    if !picks.advance() {
                        break;
                    }
                }
            }
            // A broken rule does not end the search: the walks look for the
            // rules no short sequence breaks, and for shorter stories.
            if stopped.is_none() && undone.is_empty() {
                for walk in 0..self.walks {
                    let random = Random::new(self.seed.wrapping_add(walk as u64));
                    if let Err(found) = self
                        .sequence(
                            self.walk_length,
                            &mut random.clone(),
                            &RefCell::new(random),
                            &mut tally,
                        )
                        .await
                    {
                        stopped = Some(found);
                        break;
                    }
                }
            }
        }

        let rules = self.rules(&tally, &proofs);
        let model = &self.config.model.0;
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
                if let (Deaths::Fail, Some(death)) = (self.deaths, &command.dies) {
                    undone.push(format!(
                        "{}.{} dies from a state the rules allow: {}",
                        proof.aggregate, command.command, death.defect
                    ));
                }
            }
        }
        undone.extend(required(&rules, &self.require_proved));
        let mut relocked = Vec::new();
        let mut unread = Vec::new();
        if let Some(file) = &self.lock {
            let mode = self.lock_mode.unwrap_or_else(LockMode::from_env);
            let locked = lock::locking(file, mode, &model.name, &rules, &self.provers);
            undone.extend(locked.reasons);
            relocked = locked.relocked;
            unread = locked.unread;
        }
        conclude(Concluded {
            rules,
            sequences: tally.sequences,
            broken: &tally.broken,
            stopped,
            undone,
            proofs,
            relocked,
            unread,
        })
    }

    /// Run the model until it waits for nothing but the clock: settle it, and
    /// answer each call it makes to a stubbed operation.
    async fn quiesce(
        &self,
        rt: &Shared,
        picks: &mut dyn Picker,
        scheduler: &RefCell<dyn Scheduler + '_>,
        trace: &mut Vec<Did>,
    ) -> Result<(), Stopped> {
        for _ in 0..1000 {
            if let Err(detail) = settle(rt, scheduler).await {
                return Err(Stopped::new("the model settles", detail.to_string(), trace));
            }
            let mut inner = rt.borrow_mut();
            if inner.calls.is_empty() {
                return Ok(());
            }
            let call = inner.calls.remove(0);
            let Some(answers) = self
                .answers
                .get(&call.operation.key)
                .filter(|answers| !answers.is_empty())
            else {
                return Err(Stopped::new(
                    "every call is answered",
                    format!(
                        "{} is stubbed and called, and Verify was given no answers for it: add .answers::<Op>([...])",
                        call.operation.full_name()
                    ),
                    trace,
                ));
            };
            let (label, answer) = &answers[picks.pick(answers.len())];
            trace.push(Did::Answered(
                call.operation.shown.clone(),
                call.args.clone(),
                label.clone(),
            ));
            *call.how.slot.borrow_mut() = Some(answer.clone());
            inner.wake(call.how.task);
        }
        Err(Stopped::new(
            "the model settles",
            "it keeps calling external systems",
            trace,
        ))
    }

    /// Hold the model, settled, against its rules: each rule it breaks is
    /// kept with the sequence so far, and the sequence goes on. A saga that
    /// died stops the search.
    fn inspect(
        &self,
        rt: &Shared,
        trace: &[Did],
        tally: &mut Tally,
        at_rest: bool,
    ) -> Result<(), Stopped> {
        let violations = std::mem::take(&mut rt.borrow_mut().violations);
        for violation in violations {
            tally.broke(&violation.rule, || violation.detail, trace);
        }
        let inner = rt.borrow();
        if let Some(death) = inner.deaths.first() {
            return Err(Stopped::new(
                "no saga dies",
                format!(
                    "saga {} run {} died with {}",
                    death.run.saga, death.run.key, death.defect
                ),
                trace,
            ));
        }
        let model = &self.config.model.0;
        let world = inner.world();
        let kinds: &[RuleKind] = if at_rest {
            &[RuleKind::Eventually]
        } else {
            &[RuleKind::ModelInvariant, RuleKind::Relation]
        };
        for rule in kinds.iter().flat_map(|kind| model.rules(*kind)) {
            let id = model.rule_id(rule);
            *tally.seen.entry(id.clone()).or_default() += 1;
            if !(rule.holds)(&world) {
                let detail = if at_rest {
                    "it does not hold once everything has run"
                } else {
                    "it does not hold with nothing left to react"
                };
                tally.broke(&id, || detail.to_string(), trace);
            }
        }
        for rule in model.rules(RuleKind::Sometimes) {
            if (rule.holds)(&world) {
                *tally.reached.entry(model.rule_id(rule)).or_default() += 1;
            }
        }
        Ok(())
    }

    /// Run one sequence on a runtime of its own. A panic in the model's code
    /// (an overflow, say) ends it: the sequence that reaches it breaks
    /// [`DIES`], with the command being sent when it died, if one was.
    async fn sequence(
        &self,
        length: usize,
        picks: &mut dyn Picker,
        scheduler: &RefCell<dyn Scheduler + '_>,
        tally: &mut Tally,
    ) -> Result<(), Stopped> {
        tally.sequences += 1;
        let mut done = Done::default();
        let ran = unwinding(self.run_sequence(length, picks, scheduler, tally, &mut done)).await;
        ran.unwrap_or_else(|payload| {
            let defect = message(&*payload);
            done.trace.push(Did::Died {
                sending: done.sending,
                defect: defect.clone(),
            });
            Err(Stopped::new(DIES, defect, &done.trace))
        })
    }

    /// Why no sequence can run: the model its handlers refuse (upstream's
    /// Layer would not build), and each command given that nothing in it decides.
    fn unrunnable(&self) -> Vec<String> {
        let model = &self.config.model.0;
        let refused = match refusal(model) {
            Err(Unbuilt::Refused(refused)) => Some(refused.to_string()),
            _ => None,
        };
        let undecided = self.actions.iter().filter_map(|action| {
            model
                .command(&action.sending.key, &action.sending.name)
                .err()
                .map(|problem| problem.to_string())
        });
        refused.into_iter().chain(undecided).collect()
    }

    /// Run a sequence on a new runtime, which ends with it.
    async fn run_sequence(
        &self,
        length: usize,
        picks: &mut dyn Picker,
        scheduler: &RefCell<dyn Scheduler + '_>,
        tally: &mut Tally,
        done: &mut Done,
    ) -> Result<(), Stopped> {
        let rt = new_runtime(
            self.config.model.0.clone(),
            // Every commit is held to its aggregate's rules, whatever the story enforces.
            Rc::new(Wiring {
                rules: Rules::Held,
                ..self.config.wiring.clone()
            }),
            // A verification records no telemetry.
            Instruments::default(),
            START,
        )
        .map_err(|unbuilt| Stopped::new("the model settles", unbuilt.to_string(), &[]))?;
        let result = self.steps(&rt, length, picks, scheduler, tally, done).await;
        let inner = rt.borrow();
        for (rule, seen) in &inner.seen {
            *tally.seen.entry(rule.clone()).or_default() += seen;
        }
        drop(inner);
        result
    }

    async fn steps(
        &self,
        rt: &Shared,
        length: usize,
        picks: &mut dyn Picker,
        scheduler: &RefCell<dyn Scheduler + '_>,
        tally: &mut Tally,
        done: &mut Done,
    ) -> Result<(), Stopped> {
        let Done {
            trace,
            sending: in_flight,
        } = done;
        for n in 0..length {
            let Action { sending, at } = &self.actions[picks.pick(self.actions.len())];
            if let Some(at) = at {
                self.clock(rt, at.millis(), picks, scheduler, tally, trace)
                    .await?;
            }
            *in_flight = Some(sending.clone());
            let sent = sending.send(rt, &format!("verify:{}", n + 1), &self.services);
            *in_flight = None;
            match sent {
                Ok(Outcome::Accepted(_)) => trace.push(Did::Sent(sending.clone(), None)),
                Ok(Outcome::Rejected(rejection)) => {
                    trace.push(Did::Sent(sending.clone(), Some(rejection)));
                }
                Err(detail) => {
                    // The story ends with the command that broke the rule: sent
                    // again, it fails the same way. A host callback's fault halts
                    // the run: the model did not settle, whatever the command was.
                    trace.push(Did::Sent(sending.clone(), None));
                    let rule = if rt.borrow().fault.is_some() {
                        "the model settles"
                    } else {
                        "every command is defined"
                    };
                    return Err(Stopped::new(rule, detail.to_string(), trace));
                }
            }
            let settled = self.quiesce(rt, picks, scheduler, trace).await;
            // A rule a commit broke is kept, whatever else went wrong after it.
            self.inspect(rt, trace, tally, false)?;
            settled?;
        }
        // Let every scheduled command and every wait run out.
        for _ in 0..1000 {
            let Some(due) = rt.borrow().next_due() else {
                break;
            };
            {
                let mut inner = rt.borrow_mut();
                inner.now = inner.now.max(due);
                trace.push(Did::Clock(inner.now));
            }
            let settled = self.quiesce(rt, picks, scheduler, trace).await;
            self.inspect(rt, trace, tally, false)?;
            settled?;
        }
        if rt.borrow().next_due().is_some() {
            return Err(Stopped::new(
                "the model comes to rest",
                "it still schedules work after 1000 moves of the clock",
                trace,
            ));
        }
        self.inspect(rt, trace, tally, true)
    }

    /// Move the clock to `at`, as a story's `.clock(..)` step does, and let
    /// what falls due by then run. A time it is already past stays behind it.
    async fn clock(
        &self,
        rt: &Shared,
        at: i64,
        picks: &mut dyn Picker,
        scheduler: &RefCell<dyn Scheduler + '_>,
        tally: &mut Tally,
        trace: &mut Vec<Did>,
    ) -> Result<(), Stopped> {
        if at <= rt.borrow().now {
            return Ok(());
        }
        rt.borrow_mut().now = at;
        trace.push(Did::Clock(at));
        let settled = self.quiesce(rt, picks, scheduler, trace).await;
        self.inspect(rt, trace, tally, false)?;
        settled
    }
}

/// What a sequence breaks when the model's code panics in it: upstream's
/// `Verify` finds the real code failing on a sequence, and is not verified.
const DIES: &str = "the model's code never dies";

/// Poll `run`, catching a panic: the payload it panicked with. What `run`
/// left behind when it panicked is dropped inside the catch too (a runtime's
/// releases run as it is dropped), so a second panic there is caught as well.
pub(super) async fn unwinding<T>(run: impl Future<Output = T>) -> Result<T, Box<dyn Any + Send>> {
    let mut run = Box::pin(run);
    // Unwind safe: a sequence that panics ends the search, and the runtime
    // it ran on is its own, dropped here.
    let ran = poll_fn(
        |cx| match panic::catch_unwind(AssertUnwindSafe(|| run.as_mut().poll(cx))) {
            Ok(Poll::Ready(done)) => Poll::Ready(Ok(done)),
            Ok(Poll::Pending) => Poll::Pending,
            Err(payload) => Poll::Ready(Err(payload)),
        },
    )
    .await;
    if ran.is_err() {
        let _ = panic::catch_unwind(AssertUnwindSafe(move || drop(run)));
    }
    ran
}

/// What a panic says: its message, when it is one.
pub(super) fn message(payload: &(dyn Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "a panic with a payload that is not a string".to_string()
    }
}
