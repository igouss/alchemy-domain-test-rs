use crate::Timestamp;
use crate::context::{Context, ContextKey};
use crate::model::Services;
use crate::telemetry::{self, ActiveSpan, AttributeKey, AttributeValue, SpanContext};
use std::borrow::Cow;
use std::fmt;

/// What a `decide` sees besides the state and the command (upstream's
/// `DecideContext`, Aggregate.ts and Decision.ts): the clock, how the
/// command was sent, and the request contexts `X` it declares
/// ([`Command::Context`](crate::Command::Context)), as [`context`](Self::context) reads them.
/// See [the context module's example](crate::context#examples).
pub struct Cx<'a, X: Context = ()> {
    now: Timestamp,
    command_id: Cow<'a, str>,
    version: Option<u64>,
    pub(crate) services: &'a Services,
    context: X::Ref<'a>,
    span: Option<&'a ActiveSpan>,
}

impl<X: Context> fmt::Debug for Cx<'_, X> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Cx")
            .field("now", &self.now)
            .field("command_id", &self.command_id)
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

impl<'a> Cx<'a> {
    /// A context to call `decide` with outside a model, in a unit test of a handler.
    /// Its annotations go nowhere. A command that declares
    /// request contexts reads them from `services` once it is
    /// [`declaring`](Self::declaring) them; an aggregate's `decide` sees its
    /// instance's version too: give it with [`at_version`](Self::at_version).
    #[must_use]
    pub fn new(
        now: Timestamp,
        command_id: impl Into<Cow<'a, str>>,
        services: &'a Services,
    ) -> Cx<'a> {
        Cx { now, command_id: command_id.into(), version: None, services, context: (), span: None }
    }

    /// A context whose annotations go to the decide span `span`.
    pub(crate) fn traced(
        now: Timestamp,
        command_id: &'a str,
        services: &'a Services,
        span: Option<&'a ActiveSpan>,
    ) -> Cx<'a> {
        Cx {
            now,
            command_id: Cow::Borrowed(command_id),
            version: None,
            services,
            context: (),
            span,
        }
    }
}

impl<'a, X: Context> Cx<'a, X> {
    /// The same context, for the command at an aggregate's instance whose
    /// version before it is `version`.
    #[must_use]
    pub fn at_version(self, version: u64) -> Cx<'a, X> {
        Cx { version: Some(version), ..self }
    }

    /// The same context, for a command that declares the request contexts
    /// `Y`.
    ///
    /// # Errors
    /// The first of `Y` the services lack.
    pub fn declaring<Y: Context>(&self) -> Result<Cx<'a, Y>, ContextKey> {
        Ok(self.with_context(Y::read(self.services)?))
    }

    /// The same context, for a command that declares the request contexts
    /// `Y`, sent with `context`: how a unit test of a handler gives `decide`
    /// what it reads with [`context`](Self::context).
    #[must_use]
    pub fn with_context<Y: Context>(&self, context: Y::Ref<'a>) -> Cx<'a, Y> {
        Cx {
            now: self.now,
            command_id: self.command_id.clone(),
            version: self.version,
            services: self.services,
            context,
            span: self.span,
        }
    }

    /// The request contexts the command declares, as it was sent with them:
    /// `&CurrentActor` for one, a tuple of references for several.
    #[must_use]
    pub fn context(&self) -> X::Ref<'a> {
        self.context
    }

    /// The id the command was sent under; its events' envelopes carry it
    /// too. A command sent again under it is answered its first receipt,
    /// and is not decided again.
    #[must_use]
    pub fn command_id(&self) -> &str {
        &self.command_id
    }

    /// For an aggregate's `decide`: its instance's version before the
    /// command, how many events it holds (`0` for a new instance). A
    /// decision's `decide` has none (`None`): it reads each instance's version
    /// from its slot.
    #[must_use]
    pub fn version(&self) -> Option<u64> {
        self.version
    }

    /// Annotate the command's decide span (upstream's `annotateCurrentSpan`):
    /// set `key` to `value`, replacing what the key held. Nothing is
    /// recorded, and `value` is never read, unless a tracer records the
    /// span.
    pub fn annotate(&self, key: impl Into<AttributeKey>, value: impl Into<AttributeValue>) {
        telemetry::annotate(self.span, key, value);
    }

    /// The decide span, when a tracer records it: what a handler passes on
    /// to correlate its own work.
    #[must_use]
    pub fn span(&self) -> Option<&SpanContext> {
        self.span.map(ActiveSpan::context)
    }

    /// The time the command is stamped with.
    #[must_use]
    pub fn now(&self) -> Timestamp {
        self.now
    }
}
