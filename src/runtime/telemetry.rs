use crate::Defect;
use crate::Timestamp;
use crate::block::Name;
use crate::dynamic::Val;
use crate::telemetry::{
    ActiveSpan, Counter, DomainAttribute, Histogram, Instruments, MetricAttributes, SpanContext,
    SpanExit, SpanStart,
};
use std::borrow::Cow;
use std::cell::RefCell;

use super::{Inner, SagaEntry, SagaOutcome, TaskKey};
use std::rc::Rc;

/// What kind of consumer a run metric records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ConsumerKind {
    View,
    Projection,
    Policy,
    Saga,
}

impl ConsumerKind {
    pub(crate) fn as_cow(self) -> Cow<'static, str> {
        Cow::Borrowed(match self {
            ConsumerKind::View => "view",
            ConsumerKind::Projection => "projection",
            ConsumerKind::Policy => "policy",
            ConsumerKind::Saga => "saga",
        })
    }
}

/// The outcome attribute recorded on telemetry spans and metrics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum MetricOutcome {
    Ok,
    Failed,
    Defect,
    Accepted,
    Reused,
    Rejected(String),
}

impl MetricOutcome {
    pub(crate) fn as_cow(&self) -> Cow<'static, str> {
        match self {
            MetricOutcome::Ok => Cow::Borrowed("ok"),
            MetricOutcome::Failed => Cow::Borrowed("failed"),
            MetricOutcome::Defect => Cow::Borrowed("defect"),
            MetricOutcome::Accepted => Cow::Borrowed("accepted"),
            MetricOutcome::Reused => Cow::Borrowed("reused"),
            MetricOutcome::Rejected(tag) => Cow::Owned(tag.clone()),
        }
    }
}

enum TelemetryState {
    Open(Vec<ActiveSpan>),
    Closed,
}

/// What a run records its telemetry with. Without a tracer it starts no span
/// and builds no attribute; without a meter it counts nothing.
pub(crate) struct RunTelemetry {
    instruments: Instruments,
    state: RefCell<TelemetryState>,
}

impl RunTelemetry {
    pub(crate) fn new(instruments: Instruments) -> Rc<RunTelemetry> {
        Rc::new(RunTelemetry { instruments, state: RefCell::new(TelemetryState::Open(Vec::new())) })
    }

    /// The span the story runs in, which what its steps start continues:
    /// `None` when it runs in none, or no tracer records spans.
    pub(crate) fn story_span(&self) -> Option<&SpanContext> {
        self.instruments.tracing.as_ref()?.continuing.as_ref()
    }

    pub(crate) fn traces(&self) -> bool {
        self.instruments.tracing.is_some()
    }

    /// Whether a view's fold of an event is traced: unless the host said not.
    pub(crate) fn traces_views(&self) -> bool {
        self.instruments.tracing.as_ref().is_none_or(|tracing| tracing.trace_views)
    }

    pub(crate) fn records(&self) -> bool {
        self.instruments.tracing.is_some() || self.instruments.meter.is_some()
    }

    /// Start a span, described only when a tracer records it and the run is open.
    pub(crate) fn start(&self, describe: impl FnOnce() -> SpanStart) -> Option<ActiveSpan> {
        if self.closed() {
            return None;
        }
        let tracer = &self.instruments.tracing.as_ref()?.tracer;
        let span = ActiveSpan::new(tracer.clone(), tracer.start(describe())?);
        if let TelemetryState::Open(open) = &mut *self.state.borrow_mut() {
            open.push(span.clone());
            Some(span)
        } else {
            None
        }
    }

    /// End a span, if it is still open: each span ends once.
    pub(crate) fn end(
        &self,
        span: Option<&ActiveSpan>,
        at: Timestamp,
        exit: impl FnOnce() -> SpanExit,
    ) {
        let Some(span) = span else {
            return;
        };
        let removed = {
            let mut state = self.state.borrow_mut();
            match &mut *state {
                TelemetryState::Open(open) => {
                    let pos = open.iter().position(|entry| entry.context() == span.context());
                    pos.map(|at_open| open.remove(at_open)).is_some()
                }
                TelemetryState::Closed => false,
            }
        };
        if removed {
            span.end(at, exit());
        }
    }

    /// Add one to a counter, its attributes made only when a meter records it.
    pub(crate) fn count(&self, counter: Counter, attributes: impl FnOnce() -> MetricAttributes) {
        if let Some(meter) = &self.instruments.meter {
            meter.add(counter, 1, attributes());
        }
    }

    pub(crate) fn observe(
        &self,
        histogram: Histogram,
        value: u64,
        attributes: impl FnOnce() -> MetricAttributes,
    ) {
        if let Some(meter) = &self.instruments.meter {
            meter.record(histogram, value, attributes());
        }
    }

    /// The run is dropped: every span still open ends as interrupted, and
    /// nothing is recorded after.
    pub(crate) fn close(&self, at: Timestamp) {
        let prev = std::mem::replace(&mut *self.state.borrow_mut(), TelemetryState::Closed);
        if let TelemetryState::Open(open) = prev {
            for span in open {
                span.end(at, SpanExit::Interrupted);
            }
        }
    }

    pub(crate) fn closed(&self) -> bool {
        matches!(*self.state.borrow(), TelemetryState::Closed)
    }
}

/// The whole milliseconds from `from` to `to`, as a histogram observes them.
pub(crate) fn millis_between(from: Timestamp, to: Timestamp) -> u64 {
    u64::try_from(to.duration_since(from).as_millis()).unwrap_or(u64::MAX)
}

pub(crate) enum Ended {
    Ok,
    Rejected(Val),
    Interrupted,
    Died(Defect),
}

impl Ended {
    /// Combine two exits, keeping the worse one: a death, then a rejection,
    /// then an interruption (Workflows.ts `statusOf`).
    pub(crate) fn merge(self, other: Ended) -> Ended {
        match (self, other) {
            (died @ Ended::Died(_), _) | (_, died @ Ended::Died(_)) => died,
            (rejected @ Ended::Rejected(_), _) | (_, rejected @ Ended::Rejected(_)) => rejected,
            (Ended::Interrupted, _) | (_, Ended::Interrupted) => Ended::Interrupted,
            (Ended::Ok, Ended::Ok) => Ended::Ok,
        }
    }
}

impl Inner {
    /// How a task that ran to its end ended: a saga run as its status says.
    pub(super) fn ended(&self, task: &TaskKey) -> Ended {
        match task {
            TaskKey::Saga(run) => match self.sagas.get(run) {
                Some(SagaEntry::Finished(SagaOutcome::Ended(Err(rejection)))) => {
                    Ended::Rejected(rejection.clone())
                }
                Some(SagaEntry::Finished(SagaOutcome::Died(defect))) => Ended::Died(defect.clone()),
                Some(SagaEntry::Finished(SagaOutcome::Interrupted)) => Ended::Interrupted,
                _ => Ended::Ok,
            },
            TaskKey::Policy { .. } | TaskKey::Scheduled { .. } => Ended::Ok,
        }
    }
}

/// What a task span stands for, for the metrics it records as it ends.
pub(crate) enum Consumer {
    /// A policy's reaction to an event committed at `committed`.
    Policy {
        policy: Name,
        committed: Timestamp,
    },
    Saga {
        saga: Name,
    },
}

/// How a task span starts, at the time its first task first runs.
type Describe = Box<dyn FnOnce(Timestamp) -> SpanStart>;

enum TaskSpanState {
    Pending { describe: Describe, tasks: usize },
    Open { active: Option<ActiveSpan>, tasks: usize, worst: Ended },
    Finished,
}

/// The span a task runs in, shared by its tasks: a policy's reaction to one
/// event for one key (upstream's one span per delivery, its routes inside,
/// is a task per route here) or a saga run. It starts when its first task
/// first runs and ends when its last task ends, worst exit first, then
/// records the run's metrics (upstream's `domain.runs` and `domain.lag`).
pub(crate) struct TaskSpan {
    telemetry: Rc<RunTelemetry>,
    consumer: Consumer,
    state: RefCell<TaskSpanState>,
}

impl TaskSpan {
    /// A span for a run, when the run records anything: `describe` says how
    /// it starts, at the time its first task first runs.
    pub(crate) fn new(
        telemetry: &Rc<RunTelemetry>,
        consumer: Consumer,
        describe: impl FnOnce(Timestamp) -> SpanStart + 'static,
    ) -> Option<Rc<TaskSpan>> {
        telemetry.records().then(|| {
            Rc::new(TaskSpan {
                telemetry: telemetry.clone(),
                consumer,
                state: RefCell::new(TaskSpanState::Pending {
                    describe: Box::new(describe),
                    tasks: 0,
                }),
            })
        })
    }

    pub(crate) fn hold(&self) {
        match &mut *self.state.borrow_mut() {
            TaskSpanState::Pending { tasks, .. } | TaskSpanState::Open { tasks, .. } => {
                *tasks += 1;
            }
            TaskSpanState::Finished => {}
        }
    }

    /// A task of it runs for the first time: it starts, unless another has.
    pub(crate) fn open(&self, now: Timestamp) {
        let describe = {
            let mut state = self.state.borrow_mut();
            if !matches!(*state, TaskSpanState::Pending { .. }) {
                return;
            }
            let TaskSpanState::Pending { describe, tasks } =
                std::mem::replace(&mut *state, TaskSpanState::Finished)
            else {
                return;
            };
            *state = TaskSpanState::Open { active: None, tasks, worst: Ended::Ok };
            describe
        };
        let active = self.telemetry.start(|| describe(now));
        if let TaskSpanState::Open { active: slot, .. } = &mut *self.state.borrow_mut() {
            *slot = active;
        }
    }

    /// The span, once started (and only when a tracer records it).
    pub(crate) fn active(&self) -> Option<ActiveSpan> {
        match &*self.state.borrow() {
            TaskSpanState::Open { active, .. } => active.clone(),
            TaskSpanState::Pending { .. } | TaskSpanState::Finished => None,
        }
    }

    /// A task of it ended: the last one ends the span and records the run.
    pub(crate) fn release(&self, now: Timestamp, ended: Ended) {
        let done = {
            let mut state = self.state.borrow_mut();
            match &mut *state {
                TaskSpanState::Open { active, tasks, worst } => {
                    let prev = std::mem::replace(worst, Ended::Ok);
                    *worst = prev.merge(ended);
                    *tasks = tasks.saturating_sub(1);
                    if *tasks > 0 || self.telemetry.closed() {
                        if *tasks == 0 {
                            *state = TaskSpanState::Finished;
                        }
                        None
                    } else {
                        let finished = (active.take(), std::mem::replace(worst, Ended::Ok));
                        *state = TaskSpanState::Finished;
                        Some(finished)
                    }
                }
                TaskSpanState::Pending { tasks, .. } => {
                    *tasks = tasks.saturating_sub(1);
                    if *tasks == 0 {
                        *state = TaskSpanState::Finished;
                    }
                    None
                }
                TaskSpanState::Finished => None,
            }
        };
        let Some((active, worst)) = done else {
            return;
        };
        self.telemetry.end(active.as_ref(), now, || match &worst {
            Ended::Ok => SpanExit::Success,
            Ended::Rejected(rejection) => SpanExit::Failure(rejection.code().to_string()),
            Ended::Interrupted => SpanExit::Interrupted,
            Ended::Died(defect) => SpanExit::Defect(defect.to_string()),
        });
        let (kind, consumer, outcome) = match &self.consumer {
            Consumer::Policy { policy, committed } => {
                self.telemetry.observe(Histogram::Lag, millis_between(*committed, now), || {
                    vec![
                        (DomainAttribute::Kind, ConsumerKind::Policy.as_cow()),
                        (DomainAttribute::Consumer, policy.to_cow()),
                    ]
                });
                let outcome = match worst {
                    Ended::Ok => MetricOutcome::Ok,
                    Ended::Rejected(_) | Ended::Interrupted | Ended::Died(_) => {
                        MetricOutcome::Failed
                    }
                };
                (ConsumerKind::Policy, policy, outcome)
            }
            Consumer::Saga { saga } => {
                // Upstream reads a failure's tag only, so its died run would
                // count `ok`; a defect is counted as one, as a query's is.
                let outcome = match &worst {
                    // Upstream's `outcomeOf` finds no failure in an interruption.
                    Ended::Ok | Ended::Interrupted => MetricOutcome::Ok,
                    Ended::Rejected(rejection) => {
                        MetricOutcome::Rejected(rejection.tag().to_string())
                    }
                    Ended::Died(_) => MetricOutcome::Defect,
                };
                (ConsumerKind::Saga, saga, outcome)
            }
        };
        self.telemetry.count(Counter::Runs, || {
            vec![
                (DomainAttribute::Kind, kind.as_cow()),
                (DomainAttribute::Consumer, consumer.to_cow()),
                (DomainAttribute::Outcome, outcome.as_cow()),
            ]
        });
    }
}
