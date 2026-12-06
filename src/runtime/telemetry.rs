//! A run's telemetry: the story's tracer and meter, the spans the run has
//! open (every one ends: what is still open when the run is dropped ends as
//! interrupted), and the span a policy's reaction or a saga run runs in.

use crate::dynamic::{Name, Val};
use crate::message::Defect;
use crate::telemetry::{
    ActiveSpan, Counter, DomainAttribute, Histogram, Instruments, MetricAttributes, SpanContext,
    SpanExit, SpanStart,
};
use crate::time::Timestamp;
use std::cell::{Cell, RefCell};

use super::{Inner, RunStatus, TaskKey};
use std::rc::Rc;

/// What a run records its telemetry with. Without a tracer it starts no span
/// and builds no attribute; without a meter it counts nothing.
pub(crate) struct RunTelemetry {
    instruments: Instruments,
    /// Every span started and not ended yet.
    open: RefCell<Vec<ActiveSpan>>,
    /// The run was dropped: what was open ended with it.
    closed: Cell<bool>,
}

impl RunTelemetry {
    pub fn new(instruments: Instruments) -> Rc<RunTelemetry> {
        Rc::new(RunTelemetry {
            instruments,
            open: RefCell::default(),
            closed: Cell::new(false),
        })
    }

    /// The span the story runs in, which what its steps start continues:
    /// `None` when it runs in none, or no tracer records spans.
    pub fn story_span(&self) -> Option<&SpanContext> {
        self.instruments.tracer.as_ref()?;
        self.instruments.continuing.as_ref()
    }

    /// Whether spans are recorded.
    pub fn traces(&self) -> bool {
        self.instruments.tracer.is_some()
    }

    /// Whether a view's fold of an event is traced: unless the host said not.
    pub fn traces_views(&self) -> bool {
        !self.instruments.untraced_views
    }

    /// Whether anything is recorded: spans or metrics.
    pub fn records(&self) -> bool {
        self.instruments.tracer.is_some() || self.instruments.meter.is_some()
    }

    /// Start a span, described only when a tracer records it.
    pub fn start(&self, describe: impl FnOnce() -> SpanStart) -> Option<ActiveSpan> {
        let tracer = self.instruments.tracer.as_ref()?;
        let span = ActiveSpan::new(tracer.clone(), tracer.start(describe())?);
        self.open.borrow_mut().push(span.clone());
        Some(span)
    }

    /// End a span, if it is still open: each span ends once.
    pub fn end(&self, span: Option<&ActiveSpan>, at: Timestamp, exit: impl FnOnce() -> SpanExit) {
        let Some(span) = span else {
            return;
        };
        let at_open = self
            .open
            .borrow()
            .iter()
            .position(|open| open.context() == span.context());
        if let Some(at_open) = at_open {
            self.open.borrow_mut().remove(at_open);
            span.end(at, exit());
        }
    }

    /// Add one to a counter, its attributes made only when a meter records it.
    pub fn count(&self, counter: Counter, attributes: impl FnOnce() -> MetricAttributes) {
        if let Some(meter) = &self.instruments.meter {
            meter.add(counter, 1, attributes());
        }
    }

    /// Record an observation of a histogram.
    pub fn observe(
        &self,
        histogram: Histogram,
        value: f64,
        attributes: impl FnOnce() -> MetricAttributes,
    ) {
        if let Some(meter) = &self.instruments.meter {
            meter.record(histogram, value, attributes());
        }
    }

    /// The run is dropped: every span still open ends as interrupted, and
    /// nothing is recorded after.
    pub fn close(&self, at: Timestamp) {
        self.closed.set(true);
        let open = std::mem::take(&mut *self.open.borrow_mut());
        for span in open {
            span.end(at, SpanExit::Interrupted);
        }
    }

    /// Whether the run was dropped.
    pub fn closed(&self) -> bool {
        self.closed.get()
    }
}

/// Milliseconds between two times, as a histogram observes them.
#[expect(
    clippy::cast_precision_loss,
    reason = "a histogram observes f64; a lag of more than 2^53 ms (285,000 years) loses precision"
)]
pub(crate) fn millis_between(from: Timestamp, to: Timestamp) -> f64 {
    (to.millis() - from.millis()) as f64
}

/// How a task ended, for the span it ran in.
pub(crate) enum Ended {
    Ok,
    /// A saga run's rejection.
    Rejected(Val),
    /// It ended interrupted.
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
pub(crate) enum Run {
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

/// The span a task runs in, shared by its tasks: a policy's reaction to one
/// event for one key (upstream's one span per delivery, its routes inside,
/// is a task per route here) or a saga run. It starts when its first task
/// first runs and ends when its last task ends, worst exit first, then
/// records the run's metrics (upstream's `domain.runs` and `domain.lag`).
pub(crate) struct TaskSpan {
    telemetry: Rc<RunTelemetry>,
    run: Run,
    describe: RefCell<Option<Describe>>,
    active: RefCell<Option<ActiveSpan>>,
    /// Its tasks that have not ended.
    tasks: Cell<usize>,
    worst: RefCell<Ended>,
}

impl TaskSpan {
    /// A span for a run, when the run records anything: `describe` says how
    /// it starts, at the time its first task first runs.
    pub fn new(
        telemetry: &Rc<RunTelemetry>,
        run: Run,
        describe: impl FnOnce(Timestamp) -> SpanStart + 'static,
    ) -> Option<Rc<TaskSpan>> {
        telemetry.records().then(|| {
            Rc::new(TaskSpan {
                telemetry: telemetry.clone(),
                run,
                describe: RefCell::new(Some(Box::new(describe))),
                active: RefCell::default(),
                tasks: Cell::new(0),
                worst: RefCell::new(Ended::Ok),
            })
        })
    }

    /// One more task runs in it.
    pub fn hold(&self) {
        self.tasks.set(self.tasks.get() + 1);
    }

    /// A task of it runs for the first time: it starts, unless another has.
    pub fn open(&self, now: Timestamp) {
        if let Some(describe) = self.describe.borrow_mut().take() {
            *self.active.borrow_mut() = self.telemetry.start(|| describe(now));
        }
    }

    /// The span, once started (and only when a tracer records it).
    pub fn active(&self) -> Option<ActiveSpan> {
        self.active.borrow().clone()
    }

    /// A task of it ended: the last one ends the span and records the run.
    pub fn release(&self, now: Timestamp, ended: Ended) {
        {
            let mut worst = self.worst.borrow_mut();
            match (&*worst, &ended) {
                // A death, then a rejection, then an interruption (Workflows.ts `statusOf`).
                (Ended::Died(_), _)
                | (_, Ended::Ok)
                | (Ended::Rejected(_), Ended::Rejected(_) | Ended::Interrupted)
                | (Ended::Interrupted, Ended::Interrupted) => {}
                _ => *worst = ended,
            }
        }
        self.tasks.set(self.tasks.get().saturating_sub(1));
        if self.tasks.get() > 0 || self.telemetry.closed() {
            return;
        }
        let worst = std::mem::replace(&mut *self.worst.borrow_mut(), Ended::Ok);
        self.telemetry
            .end(self.active.borrow().as_ref(), now, || match &worst {
                Ended::Ok => SpanExit::Success,
                Ended::Rejected(rejection) => SpanExit::Failure(format!("{rejection:?}")),
                Ended::Interrupted => SpanExit::Interrupted,
                Ended::Died(defect) => SpanExit::Defect(defect.to_string()),
            });
        let (kind, consumer, outcome) = match &self.run {
            Run::Policy { policy, committed } => {
                self.telemetry
                    .observe(Histogram::Lag, millis_between(*committed, now), || {
                        vec![
                            (DomainAttribute::Kind, "policy".to_string()),
                            (DomainAttribute::Consumer, policy.to_string()),
                        ]
                    });
                let outcome = match worst {
                    Ended::Ok => "ok",
                    Ended::Rejected(_) | Ended::Interrupted | Ended::Died(_) => "failed",
                };
                ("policy", policy, outcome.to_string())
            }
            Run::Saga { saga } => {
                // Upstream reads a failure's tag only, so its died run would
                // count `ok`; a defect is counted as one, as a query's is.
                let outcome = match worst {
                    // Upstream's `outcomeOf` finds no failure in an interruption.
                    Ended::Ok | Ended::Interrupted => "ok".to_string(),
                    Ended::Rejected(rejection) => rejection.tag().to_string(),
                    Ended::Died(_) => "defect".to_string(),
                };
                ("saga", saga, outcome)
            }
        };
        self.telemetry.count(Counter::Runs, || {
            vec![
                (DomainAttribute::Kind, kind.to_string()),
                (DomainAttribute::Consumer, consumer.to_string()),
                (DomainAttribute::Outcome, outcome),
            ]
        });
    }
}
