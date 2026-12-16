use crate::Defect;
use crate::Timestamp;
use crate::block::Name;
use crate::dynamic::Val;
use crate::telemetry::{
    ActiveSpan, Counter, DomainAttribute, Histogram, Instruments, MetricAttributes, SpanContext,
    SpanExit, SpanStart,
};
use std::borrow::Cow;
use std::cell::{Cell, RefCell};

use super::{Inner, Moment, RunStatus, TaskKey};
use std::rc::Rc;

/// What a run records its telemetry with. Without a tracer it starts no span
/// and builds no attribute; without a meter it counts nothing.
pub(crate) struct RunTelemetry {
    instruments: Instruments,
    open: RefCell<Vec<ActiveSpan>>,
    /// The run was dropped: what was open ended with it.
    closed: Cell<bool>,
}

impl RunTelemetry {
    pub(crate) fn new(instruments: Instruments) -> Rc<RunTelemetry> {
        Rc::new(RunTelemetry { instruments, open: RefCell::default(), closed: Cell::new(false) })
    }

    /// The span the story runs in, which what its steps start continues:
    /// `None` when it runs in none, or no tracer records spans.
    pub(crate) fn story_span(&self) -> Option<&SpanContext> {
        self.instruments.tracer.as_ref()?;
        self.instruments.continuing.as_ref()
    }

    pub(crate) fn traces(&self) -> bool {
        self.instruments.tracer.is_some()
    }

    /// Whether a view's fold of an event is traced: unless the host said not.
    pub(crate) fn traces_views(&self) -> bool {
        !self.instruments.untraced_views
    }

    pub(crate) fn records(&self) -> bool {
        self.instruments.tracer.is_some() || self.instruments.meter.is_some()
    }

    /// Start a span, described only when a tracer records it.
    pub(crate) fn start(&self, describe: impl FnOnce() -> SpanStart) -> Option<ActiveSpan> {
        let tracer = self.instruments.tracer.as_ref()?;
        let span = ActiveSpan::new(tracer.clone(), tracer.start(describe())?);
        self.open.borrow_mut().push(span.clone());
        Some(span)
    }

    /// End a span, if it is still open: each span ends once.
    pub(crate) fn end(
        &self,
        span: Option<&ActiveSpan>,
        at: Moment,
        exit: impl FnOnce() -> SpanExit,
    ) {
        let Some(span) = span else {
            return;
        };
        let at_open = self.open.borrow().iter().position(|open| open.context() == span.context());
        if let Some(at_open) = at_open {
            self.open.borrow_mut().remove(at_open);
            span.end(at.into(), exit());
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
    pub(crate) fn close(&self, at: Moment) {
        self.closed.set(true);
        let open = std::mem::take(&mut *self.open.borrow_mut());
        for span in open {
            span.end(at.into(), SpanExit::Interrupted);
        }
    }

    pub(crate) fn closed(&self) -> bool {
        self.closed.get()
    }
}

/// The whole milliseconds from `from` to `to`, as a histogram observes them.
pub(crate) fn millis_between(from: Moment, to: Moment) -> u64 {
    u64::try_from(to.duration_since(from).as_millis()).unwrap_or(u64::MAX)
}

pub(crate) enum Ended {
    Ok,
    Rejected(Val),
    Interrupted,
    Died(Defect),
}

impl Inner {
    /// How a task that ran to its end ended: a saga run as its status says.
    pub(super) fn ended(&self, task: &TaskKey) -> Ended {
        match task {
            TaskKey::Saga(run) => match self.sagas.get(run) {
                Some(RunStatus::Ended(Err(rejection))) => Ended::Rejected(rejection.clone()),
                Some(RunStatus::Died(defect)) => Ended::Died(defect.clone()),
                Some(RunStatus::Interrupted) => Ended::Interrupted,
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
        committed: Moment,
    },
    Saga {
        saga: Name,
    },
}

/// How a task span starts, at the time its first task first runs.
type Describe = Box<dyn FnOnce(Timestamp) -> SpanStart>;

struct TaskSpanState {
    describe: Option<Describe>,
    active: Option<ActiveSpan>,
    /// Its tasks that have not ended.
    tasks: usize,
    worst: Ended,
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
                state: RefCell::new(TaskSpanState {
                    describe: Some(Box::new(describe)),
                    active: None,
                    tasks: 0,
                    worst: Ended::Ok,
                }),
            })
        })
    }

    pub(crate) fn hold(&self) {
        self.state.borrow_mut().tasks += 1;
    }

    /// A task of it runs for the first time: it starts, unless another has.
    pub(crate) fn open(&self, now: Moment) {
        let describe = self.state.borrow_mut().describe.take();
        if let Some(describe) = describe {
            let active = self.telemetry.start(|| describe(now.into()));
            self.state.borrow_mut().active = active;
        }
    }

    /// The span, once started (and only when a tracer records it).
    pub(crate) fn active(&self) -> Option<ActiveSpan> {
        self.state.borrow().active.clone()
    }

    /// A task of it ended: the last one ends the span and records the run.
    pub(crate) fn release(&self, now: Moment, ended: Ended) {
        let done = {
            let mut state = self.state.borrow_mut();
            match (&state.worst, &ended) {
                // A death, then a rejection, then an interruption (Workflows.ts `statusOf`).
                (Ended::Died(_), _)
                | (_, Ended::Ok)
                | (Ended::Rejected(_), Ended::Rejected(_) | Ended::Interrupted)
                | (Ended::Interrupted, Ended::Interrupted) => {}
                _ => state.worst = ended,
            }
            state.tasks = state.tasks.saturating_sub(1);
            if state.tasks > 0 || self.telemetry.closed() {
                None
            } else {
                let worst = std::mem::replace(&mut state.worst, Ended::Ok);
                Some((state.active.clone(), worst))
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
                        (DomainAttribute::Kind, Cow::Borrowed("policy")),
                        (DomainAttribute::Consumer, policy.to_cow()),
                    ]
                });
                let outcome = match worst {
                    Ended::Ok => Cow::Borrowed("ok"),
                    Ended::Rejected(_) | Ended::Interrupted | Ended::Died(_) => {
                        Cow::Borrowed("failed")
                    }
                };
                ("policy", policy, outcome)
            }
            Consumer::Saga { saga } => {
                // Upstream reads a failure's tag only, so its died run would
                // count `ok`; a defect is counted as one, as a query's is.
                let outcome = match &worst {
                    // Upstream's `outcomeOf` finds no failure in an interruption.
                    Ended::Ok | Ended::Interrupted => Cow::Borrowed("ok"),
                    Ended::Rejected(rejection) => Cow::Owned(rejection.tag().to_string()),
                    Ended::Died(_) => Cow::Borrowed("defect"),
                };
                ("saga", saga, outcome)
            }
        };
        self.telemetry.count(Counter::Runs, || {
            vec![
                (DomainAttribute::Kind, Cow::Borrowed(kind)),
                (DomainAttribute::Consumer, consumer.to_cow()),
                (DomainAttribute::Outcome, outcome),
            ]
        });
    }
}
