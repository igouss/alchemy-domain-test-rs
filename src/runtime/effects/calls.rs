//! Calls to external operations: stubbed ones a story answers, real ones an
//! adapter runs.

use crate::block::Name;
use crate::dynamic::{OperationRef, Val};
use crate::runtime::{
    Call, CallId, CallOutcome, MetricOutcome, Note, Ran, Shared, Wait, Waiting, Wired,
};
use crate::saga::Interrupted;
use crate::telemetry::{
    ActiveSpan, Counter, DomainAttribute, SpanContext, SpanExit, SpanKind, SpanName, SpanStart,
};
use crate::{Defect, Exit};
use std::future::poll_fn;
use std::task::Poll;

use super::{EffectsOwner, die, pause};
use crate::Effects;

/// Withdraws a stubbed call its caller stopped waiting for (a branch that lost
/// a [`race`](crate::effects::race)): no step can answer it any more.
struct Withdraw<'a> {
    rt: &'a Shared,
    id: CallId,
    active: bool,
}

impl Drop for Withdraw<'_> {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let mut inner = self.rt.state_mut();
        inner.calls.retain(|call| call.how.id != self.id);
        inner.call_answers.remove(&self.id);
    }
}

struct ActiveCallSpan<'a> {
    rt: &'a Shared,
    system: Name,
    operation: Name,
    span: Option<ActiveSpan>,
}

impl ActiveCallSpan<'_> {
    fn finish(self, outcome: &MetricOutcome, exit: impl FnOnce() -> SpanExit) {
        let telemetry = &self.rt.setup.telemetry;
        // A run being dropped ended the span already; its calls still count.
        if !telemetry.closed() {
            telemetry.end(self.span.as_ref(), self.rt.now(), exit);
        }
        telemetry.count(Counter::ExternalCalls, || {
            vec![
                (DomainAttribute::System, self.system.to_cow()),
                (DomainAttribute::Operation, self.operation.to_cow()),
                (DomainAttribute::Outcome, outcome.as_cow()),
            ]
        });
    }
}

/// The span of one call (upstream's `Domain.external`, ExternalSystem.ts),
/// in the caller's, and its count: ended as the call ends, or as interrupted
/// when its caller stops waiting for it.
struct CallSpan<'a>(Option<ActiveCallSpan<'a>>);

impl<'a> CallSpan<'a> {
    fn start(effects: &'a Effects, operation: &OperationRef) -> CallSpan<'a> {
        let system = operation.key.system();
        let name = operation.key.name();
        let span = effects.rt.setup.telemetry.start(|| SpanStart {
            name: SpanName::External { system: system.clone(), operation: name.clone() },
            kind: SpanKind::Client,
            parent: effects.parent().cloned(),
            links: Vec::new(),
            attributes: vec![
                (DomainAttribute::System.into(), system.to_cow().into()),
                (DomainAttribute::Operation.into(), name.to_cow().into()),
            ],
            at: effects.now(),
        });
        CallSpan(Some(ActiveCallSpan {
            rt: &effects.rt,
            system: system.clone(),
            operation: name.clone(),
            span,
        }))
    }

    fn context(&self) -> Option<SpanContext> {
        self.0.as_ref()?.span.as_ref().map(|span| span.context().clone())
    }

    fn end(mut self, exit: &Exit<Val, Val>) {
        let Some(active) = self.0.take() else {
            return;
        };
        let outcome = if matches!(exit, Exit::Success(_)) {
            MetricOutcome::Ok
        } else {
            MetricOutcome::Failed
        };
        active.finish(&outcome, || match exit {
            Exit::Success(_) => SpanExit::Success,
            Exit::Failure(error) => SpanExit::Failure(format!("{error:?}")),
            Exit::Die(defect) => SpanExit::Defect(defect.to_string()),
        });
    }
}

/// A call its caller stopped waiting for: dropped with its task, or with a
/// branch that lost a race.
impl Drop for CallSpan<'_> {
    fn drop(&mut self) {
        if let Some(active) = self.0.take() {
            active.finish(&MetricOutcome::Failed, || SpanExit::Interrupted);
        }
    }
}

impl Effects {
    /// Call an external operation with its arguments: the story answers a
    /// stubbed one, and the others run through their adapters. A call that
    /// dies ends the task with the defect.
    ///
    /// # Errors
    /// The error the system refused with; `Interrupted` when the saga run
    /// it waits in is interrupted first (it stops waiting for the call).
    pub(crate) async fn call_ref(
        &self,
        operation: OperationRef,
        args: Val,
    ) -> Result<Result<Val, Val>, Interrupted> {
        if let EffectsOwner::Policy { handling: Some(handling) } = &self.owner {
            handling.called(&self.rt, &operation);
        }
        let wired = self.rt.setup.wiring.wired(&operation.key);
        // An adapter that observes its calls records their spans itself, in
        // the caller's span; every other call has a span of its own.
        let observed = matches!(wired, Some(Wired::Adapted(adapter)) if adapter.observes_calls);
        let span = (!observed).then(|| CallSpan::start(self, &operation));
        let within = match &span {
            Some(span) => span.context(),
            None => self.parent().cloned(),
        };
        // A call its run stopped waiting for drops its span, which ends it as interrupted.
        let exit = self.calling(operation, args, wired, within).await?;
        if let Some(span) = span {
            span.end(&exit);
        }
        match exit {
            Exit::Success(value) => Ok(Ok(value)),
            Exit::Failure(error) => Ok(Err(error)),
            Exit::Die(defect) => die(&self.rt, defect).await,
        }
    }

    /// How a call ended: one to an operation nothing answers dies.
    async fn calling(
        &self,
        operation: OperationRef,
        args: Val,
        wired: Option<&Wired>,
        within: Option<SpanContext>,
    ) -> Result<Exit<Val, Val>, Interrupted> {
        let adapter = match wired {
            Some(Wired::Stubbed) => return self.answered(operation, args).await,
            Some(Wired::Adapted(adapter)) => adapter,
            None => {
                let missing = self.rt.setup.wiring.runner.unanswered();
                return Ok(Exit::Die(Defect::new(format!(
                    "{} is called, and {missing}",
                    operation.full_name()
                ))));
            }
        };
        let id = {
            let mut inner = self.rt.state_mut();
            let id = CallId(inner.next());
            inner.observed.push(Call::new(
                operation,
                args.clone(),
                Ran { id, outcome: CallOutcome::InFlight },
            ));
            id
        };
        let mut running = (adapter.call)(args, within);
        let exit = poll_fn(|context| {
            let polled = running.as_mut().poll(context);
            if polled.is_pending() {
                if let Err(interrupted) = self.interruption() {
                    return Poll::Ready(Err(interrupted));
                }
                self.rt.mark_external();
            }
            polled.map(Ok)
        })
        .await?;
        let exit = match exit {
            Ok(exit) => exit,
            Err(fault) => {
                // The host's adapter failed: the run halts with its fault.
                let defect = fault.defect();
                self.rt.fault(fault);
                return Ok(Exit::Die(defect));
            }
        };
        if let Some(call) = self.rt.state_mut().observed.iter_mut().find(|call| call.how.id == id) {
            call.how.outcome = CallOutcome::Completed(exit.clone());
        }
        Ok(exit)
    }

    /// A call to a stubbed operation: it waits for the story's answer, or
    /// until its saga run is interrupted (no step can answer it then).
    async fn answered(
        &self,
        operation: OperationRef,
        args: Val,
    ) -> Result<Exit<Val, Val>, Interrupted> {
        let id = {
            let task = self.rt.running_task();
            let mut inner = self.rt.state_mut();
            let id = CallId(inner.next());
            inner.calls.push_back(Call::new(operation, args, Waiting { id, task }));
            id
        };
        let mut withdraw = Withdraw { rt: &self.rt, id, active: true };
        loop {
            let step = {
                let mut inner = self.rt.state_mut();
                if let Some(answer) = inner.call_answers.remove(&id) {
                    Ok(Some(answer))
                } else {
                    self.check_interrupted(&inner).map(|()| None)
                }
            };
            if let Some(answer) = step? {
                withdraw.active = false;
                return Ok(answer);
            }
            pause(&self.rt, Note::Parked(Wait::default())).await;
        }
    }
}
