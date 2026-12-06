//! What a span is: its identity ([`SpanContext`]), its name, its kind, the
//! links it carries, how it starts ([`SpanStart`]) and how it ends
//! ([`SpanExit`]).

use super::Attributes;
use crate::dynamic::Name;
use crate::time::Timestamp;
use std::fmt;
use std::rc::Rc;

/// A trace's id: what every span of one trace shares. The tracer mints it
/// (as a hex string of 32 digits, OpenTelemetry's width, for a tracer that
/// follows it); the runtime only keeps it and passes it on.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TraceId(Rc<str>);

/// A span's id within its trace (16 hex digits for a tracer that follows
/// OpenTelemetry). The tracer mints it.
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
    };
}

id!(TraceId);
id!(SpanId);

/// A span's identity, as upstream stores it with what the span caused
/// (`Telemetry.TraceJson`): later work continues its trace (a child) or
/// links to it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SpanContext {
    pub trace_id: TraceId,
    pub span_id: SpanId,
    pub sampled: bool,
}

/// What a span stands for, as OpenTelemetry kinds them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SpanKind {
    Internal,
    Server,
    Client,
    Producer,
    Consumer,
}

/// What decides a command, as a span names it: an aggregate's command
/// (`Wallet.Debit`) or a decision (`TransferMoney`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Decider {
    Aggregate { aggregate: Name, command: Name },
    Decision(Name),
}

impl fmt::Display for Decider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Decider::Aggregate { aggregate, command } => write!(f, "{aggregate}.{command}"),
            Decider::Decision(decision) => write!(f, "{decision}"),
        }
    }
}

/// The name of a span the runtime starts. Its `Display` is upstream's
/// name: `Domain.send Wallet.Debit`, `Domain.decide Wallet.Debit`,
/// `Domain.policy AuditDebits`, ...
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SpanName {
    /// A command sent to what decides it (client): `Domain.send A.C`, or
    /// `Domain.send D` for a decision's (Model.ts).
    Send(Decider),
    /// A command decided and committed (server): `Domain.decide A.C` or
    /// `Domain.decide D` (Kernel.ts).
    Decide(Decider),
    /// A command scheduled to be sent later (client): `Domain.schedule A.C`.
    Schedule { aggregate: Name, command: Name },
    /// A scheduled command cancelled (client): `Domain.unschedule A`.
    Unschedule { aggregate: Name },
    /// A policy's reaction to one event, for one key (consumer).
    Policy(Name),
    /// A view key folding an event (consumer).
    View(Name),
    /// A projection handling a batch of inputs for one key (consumer).
    Projection(Name),
    /// A saga run (consumer).
    Saga(Name),
    /// A call to an external system's operation (client): `Domain.external System.op`.
    External { system: Name, operation: Name },
    /// A query answering one request.
    Query(Name),
    /// A rewrite run on one instance (client): `Domain.rewrite A.R`.
    Rewrite { aggregate: Name, rewrite: Name },
    /// A compaction run on one instance (client): `Domain.compact A.C`.
    Compact { aggregate: Name, compaction: Name },
    /// A compaction's `archive` of what it replaces: `Domain.compaction C`.
    Compaction(Name),
}

impl fmt::Display for SpanName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SpanName::Send(decider) => write!(f, "Domain.send {decider}"),
            SpanName::Decide(decider) => write!(f, "Domain.decide {decider}"),
            SpanName::Schedule { aggregate, command } => {
                write!(f, "Domain.schedule {aggregate}.{command}")
            }
            SpanName::Unschedule { aggregate } => write!(f, "Domain.unschedule {aggregate}"),
            SpanName::Policy(policy) => write!(f, "Domain.policy {policy}"),
            SpanName::View(view) => write!(f, "Domain.view {view}"),
            SpanName::Projection(projection) => write!(f, "Domain.projection {projection}"),
            SpanName::Saga(saga) => write!(f, "Domain.saga {saga}"),
            SpanName::External { system, operation } => {
                write!(f, "Domain.external {system}.{operation}")
            }
            SpanName::Query(query) => write!(f, "Domain.query {query}"),
            SpanName::Rewrite { aggregate, rewrite } => {
                write!(f, "Domain.rewrite {aggregate}.{rewrite}")
            }
            SpanName::Compact {
                aggregate,
                compaction,
            } => write!(f, "Domain.compact {aggregate}.{compaction}"),
            SpanName::Compaction(compaction) => write!(f, "Domain.compaction {compaction}"),
        }
    }
}

impl SpanName {
    /// The span name a text reads, as its `Display` writes it
    /// (`Domain.decide Wallet.Debit`): `None` for a text no span is named.
    #[must_use]
    pub fn parse(text: &str) -> Option<SpanName> {
        let (kind, rest) = text.strip_prefix("Domain.")?.split_once(' ')?;
        let one = || Name::new(rest);
        let two = || {
            rest.split_once('.')
                .map(|(first, second)| (Name::new(first), Name::new(second)))
        };
        let decider = || match two() {
            Some((aggregate, command)) => Decider::Aggregate { aggregate, command },
            None => Decider::Decision(one()),
        };
        Some(match kind {
            "send" => SpanName::Send(decider()),
            "decide" => SpanName::Decide(decider()),
            "schedule" => {
                let (aggregate, command) = two()?;
                SpanName::Schedule { aggregate, command }
            }
            "unschedule" => SpanName::Unschedule { aggregate: one() },
            "policy" => SpanName::Policy(one()),
            "view" => SpanName::View(one()),
            "projection" => SpanName::Projection(one()),
            "saga" => SpanName::Saga(one()),
            "external" => {
                let (system, operation) = two()?;
                SpanName::External { system, operation }
            }
            "query" => SpanName::Query(one()),
            "rewrite" => {
                let (aggregate, rewrite) = two()?;
                SpanName::Rewrite { aggregate, rewrite }
            }
            "compact" => {
                let (aggregate, compaction) = two()?;
                SpanName::Compact {
                    aggregate,
                    compaction,
                }
            }
            "compaction" => SpanName::Compaction(one()),
            _ => return None,
        })
    }
}

/// A link from a span to another one it does not continue: what a
/// scheduled command's decide, a saga run and a projection batch carry.
#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub context: SpanContext,
    pub attributes: Attributes,
}

/// A span as the runtime starts it: what a [`Tracer`](super::Tracer) is
/// given to mint its context.
#[derive(Clone, Debug, PartialEq)]
pub struct SpanStart {
    pub name: SpanName,
    pub kind: SpanKind,
    /// The span it continues: `None` starts a trace of its own (a root).
    pub parent: Option<SpanContext>,
    pub links: Vec<Link>,
    pub attributes: Attributes,
    /// The time on the run's clock.
    pub at: Timestamp,
}

/// How a span ended.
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

#[cfg(test)]
mod tests {
    use super::{Decider, SpanName};
    use crate::dynamic::Name;

    #[test]
    fn every_span_name_parses_back_from_its_display() {
        let n = Name::new;
        let names = [
            SpanName::Send(Decider::Aggregate {
                aggregate: n("Wallet"),
                command: n("Debit"),
            }),
            SpanName::Send(Decider::Decision(n("Transfer"))),
            SpanName::Decide(Decider::Aggregate {
                aggregate: n("Wallet"),
                command: n("Debit"),
            }),
            SpanName::Decide(Decider::Decision(n("Transfer"))),
            SpanName::Schedule {
                aggregate: n("Wallet"),
                command: n("Expire"),
            },
            SpanName::Unschedule {
                aggregate: n("Wallet"),
            },
            SpanName::Policy(n("Audit")),
            SpanName::View(n("Balance")),
            SpanName::Projection(n("Ledger")),
            SpanName::Saga(n("Payout")),
            SpanName::External {
                system: n("Scorer"),
                operation: n("score"),
            },
            SpanName::Query(n("Statement")),
            SpanName::Rewrite {
                aggregate: n("Wallet"),
                rewrite: n("Rename"),
            },
            SpanName::Compact {
                aggregate: n("Wallet"),
                compaction: n("BringForward"),
            },
            SpanName::Compaction(n("BringForward")),
        ];
        for name in names {
            assert_eq!(SpanName::parse(&name.to_string()), Some(name));
        }
        for text in [
            "Domain.sent Wallet.Debit",
            "Domain.schedule Wallet",
            "Wallet.Debit",
        ] {
            assert_eq!(SpanName::parse(text), None, "{text}");
        }
    }
}
