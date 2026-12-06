//! Asking a query (upstream's `Domain.query`, Query.ts), as a story's step
//! or a host's embedder does: the run's own handler answers, in a span of
//! its own, and is counted by outcome.

use crate::dynamic::{BuiltQuery, Fault, Key, Name, Val};
use crate::message::Exit;
use crate::model::{ModelDef, Services, World};
use crate::query::{Ask, PageOptions, PageRequest};
use crate::runtime::{RunTelemetry, Shared};
use crate::telemetry::{
    self, ActiveSpan, Counter, DomainAttribute, SpanContext, SpanExit, SpanKind, SpanName,
    SpanStart,
};
use crate::time::Timestamp;

/// A query to ask, and who asks it.
pub(crate) struct Asking<'a> {
    /// The query's place among the model's.
    pub query: usize,
    pub input: &'a Val,
    /// The page asked for, of a query that answers pages.
    pub page: &'a PageOptions,
    /// The services it asks as: who the caller is.
    pub services: &'a Services,
    /// The span it is asked in, when a tracer recorded it.
    pub parent: Option<SpanContext>,
}

/// The place of the model's query that `key` finds, if it has one.
pub(crate) fn query_at(model: &ModelDef, key: &Key) -> Option<usize> {
    model
        .queries
        .iter()
        .position(|def| key.finds(&def.name, def.ty))
}

/// Ask the run's own query its input: its answer (a page of a paged
/// query), its rejection, or its defect.
///
/// # Errors
/// The fault of the host's query, which halts the run.
pub(crate) fn ask(rt: &Shared, asking: Asking<'_>) -> Result<Exit<Val, Val>, Fault> {
    let Asking {
        query,
        input,
        page,
        services,
        parent,
    } = asking;
    let name = rt.borrow().model.queries[query].name.clone();
    let telemetry = rt.borrow().telemetry.clone();
    let span = telemetry.start(|| SpanStart {
        name: SpanName::Query(name.clone()),
        kind: SpanKind::Internal,
        parent,
        links: Vec::new(),
        attributes: vec![(DomainAttribute::Query.into(), name.as_str().into())],
        at: Timestamp::from_millis(rt.borrow().now),
    });
    let answer = {
        let inner = rt.borrow();
        let handler = inner.handlers.queries[query].clone();
        let ask = Ask {
            world: World { inner: &inner },
            services,
            now: Timestamp::from_millis(inner.now),
            span: span.as_ref(),
        };
        match handler {
            // A query that answers one result reads no page options, as
            // upstream's host reads none for a query that is not paged.
            BuiltQuery::Single(handle) => handle(input, &ask),
            // Clamped to the page sizes of the run's own implementation.
            BuiltQuery::Paged(paged) => {
                let request = PageRequest {
                    after: page.after.clone(),
                    take: paged.take.clamp(page.take),
                };
                (paged.answer)(input, &request, &ask).map(|exit| match exit {
                    Exit::Success(page) => {
                        telemetry::annotate(span.as_ref(), DomainAttribute::QueryRows, page.rows());
                        Exit::Success(page.page().clone())
                    }
                    Exit::Failure(rejection) => Exit::Failure(rejection),
                    Exit::Die(defect) => Exit::Die(defect),
                })
            }
        }
    };
    let now = Timestamp::from_millis(rt.borrow().now);
    answered(&telemetry, span.as_ref(), &name, &answer, now);
    // The host's query failed: the run halts with its fault.
    answer.inspect_err(|fault| rt.borrow_mut().fault(fault.clone()))
}

/// A query answered: its span says how, and ends; it is counted by outcome.
fn answered(
    telemetry: &RunTelemetry,
    span: Option<&ActiveSpan>,
    query: &Name,
    answer: &Result<Exit<Val, Val>, Fault>,
    now: Timestamp,
) {
    let outcome = match answer {
        Ok(Exit::Success(_)) => "ok",
        Ok(Exit::Failure(rejection)) => rejection.tag(),
        Ok(Exit::Die(_)) | Err(_) => "defect",
    };
    telemetry::annotate(span, DomainAttribute::Outcome, outcome);
    telemetry.end(span, now, || match answer {
        Ok(Exit::Success(_)) => SpanExit::Success,
        Ok(Exit::Failure(rejection)) => SpanExit::Failure(format!("{rejection:?}")),
        Ok(Exit::Die(defect)) => SpanExit::Defect(defect.to_string()),
        Err(fault) => SpanExit::Defect(format!("a host callback failed: {fault}")),
    });
    telemetry.count(Counter::Queries, || {
        vec![
            (DomainAttribute::Query, query.to_string()),
            (DomainAttribute::Outcome, outcome.to_string()),
        ]
    });
}
