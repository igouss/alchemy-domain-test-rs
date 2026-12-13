//! What a `decide` sees besides the state and the command.

use crate::Timestamp;
use crate::context::{Context, ContextKey};
use crate::model::Services;
use crate::telemetry::{self, ActiveSpan, AttributeValue, SpanContext};
use crate::{Int, Str};
use std::fmt;

/// What a `decide` sees besides the state and the command (upstream's
/// `DecideContext`, Aggregate.ts and Decision.ts): the clock, how the
/// command was sent, and the request contexts `X` it declares
/// ([`Command::Context`](crate::Command::Context)), as [`context`](Self::context) reads them.
pub struct Cx<'a, X: Context = ()> {
    now: Timestamp,
    command_id: Str,
    /// The instance's version before the command, for an aggregate's `decide`.
    version: Option<Int>,
    pub(super) services: &'a Services,
    context: X::Ref<'a>,
    /// The decide span, when the run records one.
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
    /// A context to call `decide` with outside a model, for the command
    /// sent under `command_id` with `services`: in a unit test of a handler,
    /// or a prover. Its annotations go nowhere. A command that declares
    /// request contexts reads them from `services` once it is
    /// [`declaring`](Self::declaring) them; an aggregate's `decide` sees its
    /// instance's version too: give it with [`at_version`](Self::at_version).
    #[must_use]
    pub fn new(now: Timestamp, command_id: impl Into<Str>, services: &'a Services) -> Cx<'a> {
        Cx { now, command_id: command_id.into(), version: None, services, context: (), span: None }
    }

    /// A context whose annotations go to the decide span `span`.
    pub(crate) fn traced(
        now: Timestamp,
        command_id: &str,
        services: &'a Services,
        span: Option<&'a ActiveSpan>,
    ) -> Cx<'a> {
        Cx { span, ..Cx::new(now, command_id, services) }
    }
}

impl<'a, X: Context> Cx<'a, X> {
    /// The same context, for the command at an aggregate's instance whose
    /// version before it is `version`.
    #[must_use]
    pub fn at_version(self, version: impl Into<Int>) -> Cx<'a, X> {
        Cx { version: Some(version.into()), ..self }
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
    /// `Y`, sent with `context`: how a unit test of a handler, or a
    /// prover, gives `decide` what it reads with [`context`](Self::context).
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
    /// and is not decided again. In a proof, any id.
    #[must_use]
    pub fn command_id(&self) -> &Str {
        &self.command_id
    }

    /// For an aggregate's `decide`: its instance's version before the
    /// command, how many events it holds (`0` for a new instance). In a
    /// proof, any version. A decision's `decide` has none (`None`): it
    /// reads each instance's version from its slot.
    #[must_use]
    pub fn version(&self) -> Option<Int> {
        self.version
    }

    /// Annotate the command's decide span (upstream's `annotateCurrentSpan`):
    /// set `key` to `value`, replacing what the key held. Nothing is
    /// recorded, and `value` is never read, unless a tracer records the
    /// span: so a proof, whose values are symbolic, never reads one.
    pub fn annotate(&self, key: &str, value: impl Into<AttributeValue>) {
        telemetry::annotate(self.span, key, value);
    }

    /// The decide span, when a tracer records it: what a handler passes on
    /// to correlate its own work.
    #[must_use]
    pub fn span(&self) -> Option<&SpanContext> {
        self.span.map(ActiveSpan::context)
    }

    /// The time the command is stamped with. In a proof, any time.
    #[must_use]
    pub fn now(&self) -> Timestamp {
        self.now
    }
}
