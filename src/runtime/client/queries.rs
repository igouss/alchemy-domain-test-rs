//! Asking a query (upstream's `Domain.query`, Query.ts), as a story's step
//! or a host's embedder does: the run's own handler answers, in a span of
//! its own, and is counted by outcome.

use crate::block::Name;
use crate::context::{asked_without, unprovided};
use crate::dynamic::{BuiltQuery, Fault, Val};
use crate::message::{Defect, Exit};
use crate::model::Services;
use crate::query::{Ask, PageOptions, PageRequest};
use crate::runtime::{Moment, RunTelemetry, Setup, Shared};
use crate::telemetry::{
    self, ActiveSpan, Counter, DomainAttribute, SpanContext, SpanExit, SpanKind, SpanName,
    SpanStart,
};
use std::cell::Cell;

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

/// Ask the run's own query its input: its answer (a page of a paged
/// query), its rejection, or its defect.
///
/// # Errors
/// The fault of the host's query, which halts the run.
pub(crate) fn ask(rt: &Shared, asking: Asking<'_>) -> Result<Exit<Val, Val>, Fault> {
    let Asking { query, input, page, services, parent } = asking;
    let Setup { model, handlers, telemetry, .. } = &rt.setup;
    let name = &model.queries[query].name;
    let span = telemetry.start(|| SpanStart {
        name: SpanName::Query(name.clone()),
        kind: SpanKind::Internal,
        parent,
        links: Vec::new(),
        attributes: vec![(DomainAttribute::Query.into(), name.as_str().into())],
        at: rt.now().into(),
    });
    let sent = unprovided(&model.queries[query].context, services);
    let misread = Cell::new(None);
    let answer = {
        let inner = rt.state();
        let ask = Ask::new(inner.world(model, &misread), services, inner.now.into(), span.as_ref());
        let answer = match (sent, &handlers.queries[query]) {
            (Some(missing), _) => Ok(Exit::Die(asked_without(name, missing))),
            // A query that answers one result reads no page options, as
            // upstream's host reads none for a query that is not paged.
            (None, BuiltQuery::Single(handle)) => handle(input, &ask),
            // Clamped to the page sizes of the run's own implementation.
            (None, BuiltQuery::Paged(paged)) => {
                let request =
                    PageRequest { after: page.after.clone(), take: paged.take.clamp(page.take) };
                (paged.answer)(input, &request, &ask).map(|exit| match exit {
                    Exit::Success(page) => {
                        telemetry::annotate(span.as_ref(), DomainAttribute::QueryRows, page.rows());
                        Exit::Success(page.page().clone())
                    }
                    Exit::Failure(rejection) => Exit::Failure(rejection),
                    Exit::Die(defect) => Exit::Die(defect),
                })
            }
        };
        match misread.take() {
            Some(why) => answer.map(|_| Exit::Die(Defect::new(why.to_string()))),
            None => answer,
        }
    };
    answered(telemetry, span.as_ref(), name, &answer, rt.now());
    // The host's query failed: the run halts with its fault.
    answer.inspect_err(|fault| rt.state_mut().fault(fault.clone()))
}

/// A query answered: its span says how, and ends; it is counted by outcome.
fn answered(
    telemetry: &RunTelemetry,
    span: Option<&ActiveSpan>,
    query: &Name,
    answer: &Result<Exit<Val, Val>, Fault>,
    now: Moment,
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
        Err(fault) => SpanExit::Defect(fault.halting().to_string()),
    });
    telemetry.count(Counter::Queries, || {
        vec![
            (DomainAttribute::Query, query.to_string()),
            (DomainAttribute::Outcome, outcome.to_string()),
        ]
    });
}
