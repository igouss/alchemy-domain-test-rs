use crate::dynamic::Val;
use crate::telemetry::SpanContext;
use std::rc::Rc;

/// How a command is sent (upstream's `CommandMeta`).
pub(crate) struct SendMeta {
    pub command_id: Rc<str>,
    pub correlation_id: Rc<str>,
    pub parent: Parent,
    /// What tells the command apart from another sent under its id
    /// ([`Val::fingerprint`]), when its caller named the id: an accepted
    /// command's receipt keeps it, and one sent again under the id that
    /// differs is not applied. An id derived for the command has none.
    pub fingerprint: Option<Val>,
}

impl SendMeta {
    /// A command sent now, in the flow `correlation_id` (or one of its own,
    /// named after it), from the span `trace`.
    pub(crate) fn new(
        command_id: &str,
        correlation_id: Option<&str>,
        trace: Option<SpanContext>,
    ) -> SendMeta {
        let command_id: Rc<str> = command_id.into();
        let correlation_id = correlation_id.map_or_else(|| command_id.clone(), Rc::from);
        SendMeta {
            command_id,
            correlation_id,
            parent: trace.map_or(Parent::None, Parent::Continue),
            fingerprint: None,
        }
    }

    pub(crate) fn with_rc(
        command_id: Rc<str>,
        correlation_id: Option<Rc<str>>,
        trace: Option<SpanContext>,
    ) -> SendMeta {
        let correlation_id = correlation_id.unwrap_or_else(|| command_id.clone());
        SendMeta {
            command_id,
            correlation_id,
            parent: trace.map_or(Parent::None, Parent::Continue),
            fingerprint: None,
        }
    }

    /// The same, sent under an id its caller named: `command` (as it was
    /// sent, before it was sealed) tells it apart from another sent under it.
    #[must_use]
    pub(crate) fn named(self, command: &Val) -> SendMeta {
        SendMeta { fingerprint: Some(command.fingerprint()), ..self }
    }
}

/// The span a command was sent in, when a tracer recorded it, and how its
/// decide relates to it.
pub(crate) enum Parent {
    None,
    /// Its decide continues it.
    Continue(SpanContext),
    /// Its decide links to it: a scheduled command, decided long after it
    /// was scheduled.
    Link(SpanContext),
}

impl Parent {
    pub(crate) fn context(&self) -> Option<&SpanContext> {
        match self {
            Parent::None => None,
            Parent::Continue(context) | Parent::Link(context) => Some(context),
        }
    }
}
