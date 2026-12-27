use crate::telemetry::SpanContext;
use std::rc::Rc;

/// How a command is sent (upstream's `CommandMeta`).
pub(crate) struct SendMeta {
    pub command_id: Rc<str>,
    pub correlation_id: Rc<str>,
    pub parent: Parent,
    /// Whether the caller named the id, so the runtime fingerprints the
    /// command against the vault before sealing it.
    pub named: bool,
}

impl SendMeta {
    /// A command sent now, in the flow `correlation_id` (or one of its own,
    /// named after it), from the span `trace`.
    pub(crate) fn new(
        command_id: impl Into<Rc<str>>,
        correlation_id: Option<Rc<str>>,
        trace: Option<SpanContext>,
    ) -> SendMeta {
        let command_id = command_id.into();
        let correlation_id = correlation_id.unwrap_or_else(|| command_id.clone());
        SendMeta {
            command_id,
            correlation_id,
            parent: trace.map_or(Parent::None, Parent::Continue),
            named: false,
        }
    }

    /// The same, sent under an id its caller named: its command tells it
    /// apart from another sent under that id.
    #[must_use]
    pub(crate) fn named(self) -> SendMeta {
        SendMeta { named: true, ..self }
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
