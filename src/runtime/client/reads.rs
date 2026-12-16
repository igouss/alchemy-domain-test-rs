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
use crate::telemetry::{DomainAttribute, SpanContext, SpanExit, SpanKind, SpanName, SpanStart};

/// What a client reads: a view, or a stream, by its place among the model's.
#[derive(Clone, Copy, Debug)]
pub(crate) enum ReadOf {
    View(usize),
    Stream(usize),
}

pub(crate) struct Judging<'a> {
    pub read: ReadOf,
    pub mode: ReadMode,
    pub key: &'a str,
    /// The services it is sent with: who the caller is.
    pub services: &'a Services,
    pub parent: Option<SpanContext>,
}

/// Judge a client's read: `Exit::Success` lets it through, `Exit::Failure`
/// is the validator's refusal, and `Exit::Die` a defect (a context the read
/// declares that it was sent without, or a validator that died). A view or a
/// stream with no validator lets every read through; one with a validator
/// judges it in a `Domain.validate` span.
///
/// # Errors
/// The fault of a host's validator, which halts the run.
pub(crate) fn judge(rt: &Shared, judging: Judging<'_>) -> Result<Exit<(), Val>, Fault> {
    let Judging { read, mode, key, services, parent } = judging;
    let Setup { model, handlers, telemetry, .. } = &rt.setup;
    let (name, context) = match read {
        ReadOf::View(at) => (&model.views[at].name, &model.views[at].guard.context),
        ReadOf::Stream(at) => (&model.streams[at].name, &model.streams[at].guard.context),
    };
    if let Some(missing) = unprovided(context, services) {
        return Ok(Exit::Die(read_without(name, missing)));
    }
    let traced = |validate: &dyn Fn() -> Result<Exit<(), Val>, Fault>| {
        let span = telemetry.start(|| SpanStart {
            name: SpanName::Validate(name.clone()),
            kind: SpanKind::Internal,
            parent: parent.clone(),
            links: Vec::new(),
            attributes: vec![
                (DomainAttribute::Read.into(), name.to_cow().into()),
                (
                    DomainAttribute::Mode.into(),
                    std::borrow::Cow::Borrowed(match mode {
                        ReadMode::Get => "get",
                        ReadMode::List => "list",
                    })
                    .into(),
                ),
            ],
            at: rt.now().into(),
        });
        let judged = validate();
        telemetry.end(span.as_ref(), rt.now(), || match &judged {
            Ok(Exit::Success(())) => SpanExit::Success,
            Ok(Exit::Failure(rejection)) => SpanExit::Failure(format!("{rejection:?}")),
            Ok(Exit::Die(defect)) => SpanExit::Defect(defect.to_string()),
            Err(fault) => SpanExit::Defect(fault.halting().to_string()),
        });
        judged
    };
    let request = ReadRequest::new(mode, key);
    let judged = {
        let inner = rt.state();
        match read {
            ReadOf::View(at) => handlers.view_validators[at].as_ref().map(|validate| {
                traced(&|| validate(&request, inner.views.get(name, key), services))
            }),
            ReadOf::Stream(at) => handlers.stream_validators[at].as_ref().map(|validate| {
                let latest = inner.entries.get(name, key).and_then(|log| log.last());
                traced(&|| validate(&request, latest, services))
            }),
        }
    };
    let judged = judged.unwrap_or(Ok(Exit::Success(())));
    judged.inspect_err(|fault| rt.state_mut().fault(fault.clone()))
}
