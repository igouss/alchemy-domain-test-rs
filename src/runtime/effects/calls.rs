//! Calls to external operations: stubbed ones a story answers, real ones an
//! adapter runs.

use crate::dynamic::{Name, OperationRef, Val};
use crate::message::{Defect, Exit};
use crate::runtime::{Call, Note, Ran, Shared, Waiting, Wired};
use crate::saga::Interrupted;
use crate::telemetry::{
    ActiveSpan, Counter, DomainAttribute, SpanContext, SpanExit, SpanKind, SpanName, SpanStart,
};
use std::cell::RefCell;
use std::future::poll_fn;
use std::rc::Rc;
use std::task::Poll;

use super::{Effects, die, pause};

/// Withdraws a stubbed call its caller stopped waiting for (a branch that lost
/// a [`race`](crate::effects::race)): no step can answer it any more.
struct Withdraw<'a> {
    rt: &'a Shared,
    slot: Rc<RefCell<Option<Exit<Val, Val>>>>,
}

impl Drop for Withdraw<'_> {
    fn drop(&mut self) {
        if self.slot.borrow().is_some() {
            return;
        }
        (self.rt.state_mut().calls).retain(|call| !Rc::ptr_eq(&call.how.slot, &self.slot));
    }
}

/// The span of one call (upstream's `Domain.external`, ExternalSystem.ts),
/// in the caller's, and its count: ended as the call ends, or as interrupted
/// when its caller stops waiting for it.
struct CallSpan<'a> {
    rt: &'a Shared,
    system: Name,
    operation: Name,
    span: Option<ActiveSpan>,
    ended: bool,
}

impl<'a> CallSpan<'a> {
    fn start(effects: &'a Effects, operation: &OperationRef) -> CallSpan<'a> {
        let span = effects.rt.setup.telemetry.start(|| SpanStart {
            name: SpanName::External {
                system: operation.system.clone(),
                operation: operation.name.clone(),
            },
            kind: SpanKind::Client,
            parent: effects.parent().cloned(),
            links: Vec::new(),
            attributes: vec![
                (
                    DomainAttribute::System.into(),
                    operation.system.as_str().into(),
                ),
                (
                    DomainAttribute::Operation.into(),
                    operation.name.as_str().into(),
                ),
            ],
            at: effects.now(),
        });
        CallSpan {
            rt: &effects.rt,
            system: operation.system.clone(),
            operation: operation.name.clone(),
            span,
            ended: false,
        }
    }

    /// The span, when a tracer records it.
    fn context(&self) -> Option<SpanContext> {
        self.span.as_ref().map(|span| span.context().clone())
    }

    /// The call ended so.
    fn end(mut self, exit: &Exit<Val, Val>) {
        self.ended = true;
        let ok = matches!(exit, Exit::Success(_));
        self.finish(ok, || match exit {
            Exit::Success(_) => SpanExit::Success,
            Exit::Failure(error) => SpanExit::Failure(format!("{error:?}")),
            Exit::Die(defect) => SpanExit::Defect(defect.to_string()),
        });
    }

    fn finish(&self, ok: bool, exit: impl FnOnce() -> SpanExit) {
        let telemetry = &self.rt.setup.telemetry;
        // A run being dropped ended the span already; its calls still count.
        if !telemetry.closed() {
            telemetry.end(self.span.as_ref(), self.rt.now(), exit);
        }
        let outcome = if ok { "ok" } else { "failed" };
        telemetry.count(Counter::ExternalCalls, || {
            vec![
                (DomainAttribute::System, self.system.to_string()),
                (DomainAttribute::Operation, self.operation.to_string()),
                (DomainAttribute::Outcome, outcome.to_string()),
            ]
        });
    }
}

/// A call its caller stopped waiting for: dropped with its task, or with a
/// branch that lost a race.
impl Drop for CallSpan<'_> {
    fn drop(&mut self) {
        if !self.ended {
            self.finish(false, || SpanExit::Interrupted);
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

    /// How a call ended: an adapter's runs in the span `within`; one to
    /// an operation nothing answers dies.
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
            let id = inner.next();
            inner
                .observed
                .push(Call::new(operation, args.clone(), Ran { id, exit: None }));
            id
        };
        let mut running = (adapter.call)(args, within);
        let exit = poll_fn(|context| {
            let polled = running.as_mut().poll(context);
            if polled.is_pending() {
                if let Err(interrupted) = self.interruption() {
                    return Poll::Ready(Err(interrupted));
                }
                self.rt.state_mut().polling.external = true;
            }
            polled.map(Ok)
        })
        .await?;
        let exit = match exit {
            Ok(exit) => exit,
            Err(fault) => {
                // The host's adapter failed: the run halts with its fault.
                let defect = fault.defect();
                self.rt.state_mut().fault(fault);
                return Ok(Exit::Die(defect));
            }
        };
        if let Some(call) = self
            .rt
            .state_mut()
            .observed
            .iter_mut()
            .find(|call| call.how.id == id)
        {
            call.how.exit = Some(exit.clone());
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
        let slot = Rc::new(RefCell::new(None));
        {
            let mut inner = self.rt.state_mut();
            let task = inner.running();
            let waiting = Waiting {
                slot: slot.clone(),
                task,
            };
            inner.calls.push(Call::new(operation, args, waiting));
        }
        let _withdraw = Withdraw {
            rt: &self.rt,
            slot: slot.clone(),
        };
        loop {
            let answer = slot.borrow_mut().take();
            if let Some(answer) = answer {
                return Ok(answer);
            }
            self.interruption()?;
            let parked = Note::Parked {
                wake_at: None,
                signal: None,
            };
            pause(&self.rt, parked).await;
        }
    }
}
