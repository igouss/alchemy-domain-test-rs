//! Starting a saga run (upstream's `client.start`, Saga.ts), as a policy,
//! a saga, a story's step or a host's embedder does.

use crate::dynamic::Val;
use crate::model::Services;
use crate::runtime::{
    ActiveRun, Consumer, Effects, EffectsOwner, Resource, RunKey, RunTelemetry, SagaEntry, Setup,
    Shared, TaskKey, TaskSpan, Within,
};
use crate::telemetry::{DomainAttribute, Link, SpanContext, SpanKind, SpanName, SpanStart};
use std::collections::btree_map::Entry;
use std::rc::Rc;

pub(crate) struct Starting<'a> {
    /// The model's saga of this name, which it has.
    pub saga: &'a str,
    pub key: String,
    pub input: Val,
    /// The flow of what starts it; `None`: the run's own, named after its key.
    pub correlation: Option<Rc<str>>,
    /// The span it is started from, which the run's links to.
    pub parent: Option<SpanContext>,
}

/// Start a run of the model's saga under a key, unless one runs there
/// already: whichever start comes first runs, with its input (starting a
/// saga twice runs it once). The run is given no services, whoever starts it.
pub(crate) fn start(rt: &Shared, starting: Starting<'_>) {
    let Starting { saga, key, input, correlation, parent } = starting;
    let Setup { model, handlers, telemetry, .. } = &rt.setup;
    let Some(at) = model.sagas.iter().position(|def| def.name == saga) else {
        return;
    };
    let run = RunKey::new(model.sagas[at].name.clone(), key);
    rt.write_access(Resource::Run(run.clone()));
    let mut inner = rt.state_mut();
    match inner.sagas.entry(run.clone()) {
        Entry::Occupied(mut occupied) => {
            let SagaEntry::Unstarted { waiters } = occupied.get_mut() else {
                return;
            };
            let waiters = std::mem::take(waiters);
            *occupied.get_mut() = SagaEntry::Running { interrupted: false, waiters };
        }
        Entry::Vacant(vacant) => {
            vacant.insert(SagaEntry::Running { interrupted: false, waiters: Vec::new() });
        }
    }
    let base: Rc<str> = format!("saga {run}").into();
    // The run's flow: its starter's, or one named after the run's key
    // (upstream's `cause?.correlationId ?? executionId`).
    let correlation = correlation.unwrap_or_else(|| run.key.clone());
    let within = Within { span: None, host: None, correlation: Some(correlation.clone()) };
    let active = Rc::new(ActiveRun::new(run.clone()));
    let owner = EffectsOwner::Saga { run: active.clone(), cause: parent };
    // A handler that observes its runs records their spans itself.
    let span = if model.sagas[at].observes_runs {
        None
    } else {
        run_span(telemetry, &run, &correlation, owner.cause().cloned())
    };
    let id_base = base.clone();
    let handler = handlers.sagas[at].clone();
    let run_key = run.key.to_string();
    inner.spawn(
        base,
        TaskKey::Saga(run),
        span.clone(),
        Box::new(move |rt: &Shared| {
            let within = Within { span: span.and_then(|span| span.active()), ..within };
            let cx = Effects::new(rt.clone(), Services::default(), id_base, owner, within);
            let body = handler(cx.clone(), run_key, input);
            Box::pin(async move { active.conclude(&cx, body).await })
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
    TaskSpan::new(telemetry, Consumer::Saga { saga: saga.clone() }, move |at| SpanStart {
        name: SpanName::Saga(saga.clone()),
        kind: SpanKind::Consumer,
        parent: None,
        links: cause.into_iter().map(|context| Link { context, attributes: Vec::new() }).collect(),
        attributes: vec![
            (DomainAttribute::Saga.into(), saga.to_cow().into()),
            (DomainAttribute::Key.into(), (*key).into()),
            (DomainAttribute::CorrelationId.into(), (*correlation).into()),
        ],
        at,
    })
}
