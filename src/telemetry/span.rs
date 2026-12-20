use super::{Attributes, SpanName};
use crate::Timestamp;
use std::borrow::Borrow;
use std::fmt;
use std::rc::Rc;

/// A trace's id: what every span of one trace shares. The tracer mints it
/// (as a hex string of 32 digits, OpenTelemetry's width, for a tracer that
/// follows it); the runtime only keeps it and passes it on.
/// See [`Recorder`'s example](crate::telemetry::Recorder#examples).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TraceId(Rc<str>);

/// A span's id within its trace (16 hex digits for a tracer that follows
/// OpenTelemetry). The tracer mints it.
/// See [`Recorder`'s example](crate::telemetry::Recorder#examples).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SpanId(Rc<str>);

macro_rules! id {
    ($id:ident) => {
        impl $id {
            /// The id a tracer minted.
            #[must_use]
            pub fn new(id: impl Into<Rc<str>>) -> $id {
                $id(id.into())
            }

            /// The id's text, as the tracer minted it.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $id {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }

        impl AsRef<str> for $id {
            fn as_ref(&self) -> &str {
                &self.0
            }
        }

        impl Borrow<str> for $id {
            fn borrow(&self) -> &str {
                &self.0
            }
        }

        impl From<&str> for $id {
            fn from(id: &str) -> $id {
                $id(Rc::from(id))
            }
        }

        impl From<String> for $id {
            fn from(id: String) -> $id {
                $id(Rc::from(id))
            }
        }

        impl From<Rc<str>> for $id {
            fn from(id: Rc<str>) -> $id {
                $id(id)
            }
        }
    };
}

id!(TraceId);
id!(SpanId);

/// A span's identity, as upstream stores it with what the span caused
/// (`Telemetry.TraceJson`): later work continues its trace (a child) or
/// links to it. See [`Recorder`'s example](crate::telemetry::Recorder#examples).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SpanContext {
    /// The trace the span is in: every span of it shares the id.
    pub trace_id: TraceId,
    /// The id that tells the span from the others of its trace.
    pub span_id: SpanId,
    /// Whether the tracer records the span (OpenTelemetry's sampled flag).
    pub sampled: bool,
}

/// What a span stands for, as OpenTelemetry kinds them.
/// See [`Recorder`'s example](crate::telemetry::Recorder#examples).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpanKind {
    /// Work inside the domain, for no caller outside it: a query, a validator, an archive.
    Internal,
    /// Work done for a caller's request: a command decided.
    Server,
    /// A request made to something else: a command sent or scheduled, an external call.
    Client,
    /// Work run for what something else produced: a policy, a view, a projection, a saga.
    Consumer,
}

/// A link from a span to another one it does not continue: what a
/// scheduled command's decide, a saga run and a projection batch carry.
/// See [`Recorder`'s example](crate::telemetry::Recorder#examples).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct Link {
    /// The span linked to.
    pub context: SpanContext,
    /// What the link is annotated with: a projection input's `domain.stream`, ...
    pub attributes: Attributes,
}

/// A span as the runtime starts it: what a [`Tracer`](super::Tracer) is
/// given to mint its context. See [`Recorder`'s example](crate::telemetry::Recorder#examples).
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct SpanStart {
    /// What the span stands for, as upstream names it.
    pub name: SpanName,
    /// Its OpenTelemetry kind: client, server, consumer, ...
    pub kind: SpanKind,
    /// The span it continues: `None` starts a trace of its own (a root).
    pub parent: Option<SpanContext>,
    /// The spans it links to without continuing them.
    pub links: Vec<Link>,
    /// What it is annotated with as it starts: more may be set while it is open.
    pub attributes: Attributes,
    /// The time on the run's clock.
    pub at: Timestamp,
}

/// How a span ended. See [`Recorder`'s example](crate::telemetry::Recorder#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpanExit {
    /// The work ended. A command's rejection is an outcome, so its spans end
    /// so too (with `domain.outcome` the rejection's tag).
    Success,
    /// It failed with an error it declares (a saga's rejection, an external
    /// call's error, a query refusing its caller): the error as shown.
    Failure(String),
    /// It died with a defect: its text.
    Defect(String),
    /// It never ended: the run was dropped (the story ended or failed) while it
    /// still waited, or the race it was in was lost.
    Interrupted,
}
