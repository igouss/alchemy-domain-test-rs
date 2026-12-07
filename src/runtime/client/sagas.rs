//! Starting a saga run (upstream's `client.start`, Saga.ts), as a policy,
//! a saga, a story's step or a host's embedder does.

use crate::dynamic::Val;
use crate::model::Services;
use crate::runtime::{
    Consumer, Effects, Resource, RunKey, RunStatus, RunTelemetry, Setup, Shared, TaskKey, TaskSpan,
    Within,
};
use crate::telemetry::{DomainAttribute, Link, SpanContext, SpanKind, SpanName, SpanStart};
use std::rc::Rc;

/// A saga run to start, and who starts it.
pub(crate) struct Starting<'a> {
    /// The model's saga of this name, which it has.
    pub saga: &'a str,
    pub key: String,
    pub input: Val,
    /// The services the run's commands are given.
    pub services: &'a Services,
    /// The flow of what starts it; `None`: the run's own, named after its key.
    pub correlation: Option<Rc<str>>,
    /// The span it is started from, which the run's links to.
    pub parent: Option<SpanContext>,
}

/// Start a run of the model's saga under a key, unless one runs there
/// already: whichever start comes first runs, with its input (starting a
/// saga twice runs it once).
pub(crate) fn start(rt: &Shared, starting: Starting<'_>) {
    let Starting {
        saga,
        key,
        input,
        services,
        correlation,
        parent,
    } = starting;
    let Setup {
        model,
        handlers,
        telemetry,
        ..
    } = &rt.setup;
    let mut inner = rt.state_mut();
    let Some(at) = model.sagas.iter().position(|def| def.name == saga) else {
        return;
    };
    let run = RunKey::new(model.sagas[at].name.clone(), key);
    inner.polling.access.write(Resource::Run(run.clone()));
    if inner.sagas.contains_key(&run) {
        return;
    }
    inner.sagas.insert(run.clone(), RunStatus::Running);
    let base = format!("saga {run}");
    // The run's flow: its starter's, or one named after the run's key
    // (upstream's `cause?.correlationId ?? executionId`).
    let correlation = correlation.unwrap_or_else(|| run.key.as_str().into());
    // A handler that observes its runs records their spans itself.
    let span = if model.sagas[at].observes_runs {
        None
    } else {
        run_span(telemetry, &run, &correlation, parent.clone())
    };
    let services = services.clone();
    let id_base = base.clone();
    let handler = handlers.sagas[at].clone();
    inner.spawn(
        base,
        None,
        TaskKey::Saga(run.clone()),
        span.clone(),
        Box::new(move |rt: &Shared| {
            let within = Within {
                span: span.and_then(|span| span.active()),
                host: None,
                cause: parent,
                correlation: Some(correlation),
            };
            let cx = Effects::new(rt.clone(), services, &id_base, Some(run.clone()), within);
            let rt = rt.clone();
            let running = handler(cx, run.key.clone(), input);
            Box::pin(async move {
                let ended = running.await;
                rt.state_mut().end_run(&run, RunStatus::Ended(ended));
            })
        }),
    );
}

/// The span of a saga run (upstream's `Domain.saga`, Saga.ts): a trace
/// of its own, linked to the span that started it.
fn run_span(
    telemetry: &Rc<RunTelemetry>,
    run: &RunKey,
    correlation: &Rc<str>,
    cause: Option<SpanContext>,
) -> Option<Rc<TaskSpan>> {
    if !telemetry.records() {
        return None;
    }
    let saga = run.saga.clone();
    let key = run.key.clone();
    let correlation = correlation.clone();
    TaskSpan::new(
        telemetry,
        Consumer::Saga { saga: saga.clone() },
        move |at| SpanStart {
            name: SpanName::Saga(saga.clone()),
            kind: SpanKind::Consumer,
            parent: None,
            links: cause
                .into_iter()
                .map(|context| Link {
                    context,
                    attributes: Vec::new(),
                })
                .collect(),
            attributes: vec![
                (DomainAttribute::Saga.into(), saga.as_str().into()),
                (DomainAttribute::Key.into(), key.into()),
                (DomainAttribute::CorrelationId.into(), (*correlation).into()),
            ],
            at,
        },
    )
}
