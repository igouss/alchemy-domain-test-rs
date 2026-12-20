//! A client's read of a view or a stream, judged as upstream's Api judges
//! it (Api.ts): sent with the request contexts the view or the stream
//! declares, then let through or refused by its validator, in a span of
//! its own (Model.ts).

use crate::Exit;
use crate::context::{read_without, unprovided};
use crate::dynamic::{Fault, Val};
use crate::model::Services;
use crate::read::{ReadMode, ReadRequest};
use crate::runtime::{Setup, Shared};
use crate::stream::StoredEntry;
use crate::telemetry::{DomainAttribute, SpanContext, SpanExit, SpanKind, SpanName, SpanStart};

/// What a client reads: a view, or a stream, by its place among the model's.
#[derive(Clone, Copy, Debug)]
pub(crate) enum ReadOf {
    View(usize),
    Stream(usize),
}

/// The value looked up in the runtime's state for a validated read, passed to
/// the caller's projection under the same `rt.state()` borrow.
pub(crate) enum ReadTarget<'a> {
    View(Option<&'a Val>),
    Stream(Option<&'a [StoredEntry]>),
}

pub(crate) struct Judging<'a> {
    pub read: ReadOf,
    pub mode: ReadMode,
    pub key: &'a str,
    /// The services it is sent with: who the caller is.
    pub services: &'a Services,
    pub parent: Option<SpanContext>,
}

/// Judge a client's read and, when allowed, project the already-looked-up view
/// state or stream entries under the same `rt.state()` borrow: `Exit::Success`
/// returns the projected value, `Exit::Failure` is the validator's refusal,
/// and `Exit::Die` a defect (a context the read declares that it was sent
/// without, or a validator that died). A view or a stream with no validator
/// lets every read through; one with a validator judges it in a
/// `Domain.validate` span.
///
/// # Errors
/// The fault of a host's validator, which halts the run.
pub(crate) fn judge_read<T>(
    rt: &Shared,
    judging: Judging<'_>,
    project: impl FnOnce(ReadTarget<'_>) -> T,
) -> Result<Exit<T, Val>, Fault> {
    let Judging { read, mode, key, services, parent } = judging;
    let Setup { model, handlers, .. } = &rt.setup;
    let (name, context) = match read {
        ReadOf::View(at) => (
            &model.views[at].name,
            model.views[at].guard.as_ref().map_or(&[][..], |guard| &guard.context),
        ),
        ReadOf::Stream(at) => (
            &model.streams[at].name,
            model.streams[at].guard.as_ref().map_or(&[][..], |guard| &guard.context),
        ),
    };
    if let Some(missing) = unprovided(context, services) {
        return Ok(Exit::Die(read_without(name, missing)));
    }
    let request = ReadRequest::new(mode, key);
    let inner = rt.state();
    let (target, judged) = match read {
        ReadOf::View(at) => {
            let state = inner.views.get(name, key).map(|view| &view.state);
            let judged = handlers.view_validators[at].as_ref().map(|validate| {
                traced(rt, name, mode, parent.as_ref(), || validate(&request, state, services))
            });
            (ReadTarget::View(state), judged)
        }
        ReadOf::Stream(at) => {
            let log = inner.entries.get(name, key).map(|log| log.entries.as_slice());
            let latest = log.and_then(|entries| entries.last()).map(|stored| &stored.entry);
            let judged = handlers.stream_validators[at].as_ref().map(|validate| {
                traced(rt, name, mode, parent.as_ref(), || validate(&request, latest, services))
            });
            (ReadTarget::Stream(log), judged)
        }
    };
    let judged = rt.host(judged.unwrap_or(Ok(Exit::Success(()))))?;
    Ok(match judged {
        Exit::Success(()) => Exit::Success(project(target)),
        Exit::Failure(rejection) => Exit::Failure(rejection),
        Exit::Die(defect) => Exit::Die(defect),
    })
}

fn traced(
    rt: &Shared,
    name: &crate::block::Name,
    mode: ReadMode,
    parent: Option<&SpanContext>,
    validate: impl FnOnce() -> Result<Exit<(), Val>, Fault>,
) -> Result<Exit<(), Val>, Fault> {
    let telemetry = &rt.setup.telemetry;
    let span = telemetry.start(|| SpanStart {
        name: SpanName::Validate(name.clone()),
        kind: SpanKind::Internal,
        parent: parent.cloned(),
        links: Vec::new(),
        attributes: vec![
            (DomainAttribute::Read.into(), name.to_cow().into()),
            (DomainAttribute::Mode.into(), std::borrow::Cow::Borrowed(mode.as_str()).into()),
        ],
        at: rt.now(),
    });
    let judged = validate();
    telemetry.end(span.as_ref(), rt.now(), || match &judged {
        Ok(Exit::Success(())) => SpanExit::Success,
        Ok(Exit::Failure(rejection)) => SpanExit::Failure(format!("{rejection:?}")),
        Ok(Exit::Die(defect)) => SpanExit::Defect(defect.to_string()),
        Err(fault) => SpanExit::Defect(fault.halting().to_string()),
    });
    judged
}
