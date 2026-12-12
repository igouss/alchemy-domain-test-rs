//! A client's read of a view or a stream, judged as upstream's Api judges
//! it (Api.ts): sent with the request contexts the view or the stream
//! declares, then let through or refused by its validator.

use crate::context::{read_without, unprovided};
use crate::dynamic::{Fault, ReadMode, ReadRequest, Val};
use crate::message::Exit;
use crate::model::Services;
use crate::runtime::{Setup, Shared};

/// What a client reads: a view, or a stream, by its place among the model's.
#[derive(Clone, Copy, Debug)]
pub(crate) enum ReadOf {
    View(usize),
    Stream(usize),
}

/// A client's read of one key.
#[derive(Clone, Copy)]
pub(crate) struct Judging<'a> {
    pub read: ReadOf,
    pub mode: ReadMode,
    pub key: &'a str,
    /// The services it is sent with: who the caller is.
    pub services: &'a Services,
}

/// Judge a client's read: `Exit::Success` lets it through, `Exit::Failure`
/// is the validator's refusal, and `Exit::Die` a defect (a context the read
/// declares that it was sent without, or a validator that died). A view or a
/// stream with no validator lets every read through.
///
/// # Errors
/// The fault of a host's validator, which halts the run.
pub(crate) fn judge(rt: &Shared, judging: Judging<'_>) -> Result<Exit<(), Val>, Fault> {
    let Judging { read, mode, key, services } = judging;
    let Setup { model, handlers, .. } = &rt.setup;
    let (name, context) = match read {
        ReadOf::View(at) => (&model.views[at].name, &model.views[at].guard.context),
        ReadOf::Stream(at) => (&model.streams[at].name, &model.streams[at].guard.context),
    };
    if let Some(missing) = unprovided(context, services) {
        return Ok(Exit::Die(read_without(name, missing)));
    }
    let request = ReadRequest::new(mode, key);
    let place = (name.clone(), key.to_string());
    let judged = {
        let inner = rt.state();
        match read {
            ReadOf::View(at) => handlers.view_validators[at]
                .as_ref()
                .map(|validate| validate(&request, inner.views.get(&place), services)),
            ReadOf::Stream(at) => handlers.stream_validators[at].as_ref().map(|validate| {
                let latest = inner.entries.get(&place).and_then(|log| log.last());
                validate(&request, latest, services)
            }),
        }
    };
    let judged = judged.unwrap_or(Ok(Exit::Success(())));
    judged.inspect_err(|fault| rt.state_mut().fault(fault.clone()))
}
