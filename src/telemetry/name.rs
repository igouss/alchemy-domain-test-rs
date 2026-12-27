use crate::block::Name;
use crate::decision::Decision;
use crate::projection::Projection;
use crate::query::Query;
use crate::rewrite::{Compaction, Rewrite};
use crate::saga::{Operation, Saga};
use crate::{Aggregate, Block, Command, Policy, View};
use std::fmt;
use std::str::FromStr;

/// What decides a command, as a span names it.
/// See [`Recorder`'s example](crate::telemetry::Recorder#examples).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Decider {
    /// An aggregate's command: `Wallet.Debit`.
    Aggregate {
        /// The aggregate that lists the command: `Wallet`.
        aggregate: Name,
        /// The command: `Debit`.
        command: Name,
    },
    /// A decision, by its name, which is its command's: `TransferMoney`.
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
/// See [`Recorder`'s example](crate::telemetry::Recorder#examples).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum SpanName {
    /// A command sent to what decides it (client): `Domain.send A.C`, or
    /// `Domain.send D` for a decision's (Model.ts).
    Send(Decider),
    /// A command decided and committed (server): `Domain.decide A.C` or
    /// `Domain.decide D` (Kernel.ts).
    Decide(Decider),
    /// Reading a command's receipt without sending it again (client):
    /// `Domain.receipt A.C` (Model.ts).
    Receipt {
        /// The aggregate whose instance kept the receipt.
        aggregate: Name,
        /// The command whose receipt is looked up.
        command: Name,
    },
    /// A command scheduled to be sent later (client): `Domain.schedule A.C`.
    Schedule {
        /// The aggregate whose instance the command is scheduled on.
        aggregate: Name,
        /// The command scheduled.
        command: Name,
    },
    /// A scheduled command cancelled (client): `Domain.unschedule A`.
    Unschedule {
        /// The aggregate whose instance the command was scheduled on.
        aggregate: Name,
    },
    /// A policy's reaction to one event, for one key (consumer).
    Policy(Name),
    /// A view key folding an event (consumer).
    View(Name),
    /// A projection handling a batch of inputs for one key (consumer).
    Projection(Name),
    /// A saga run (consumer).
    Saga(Name),
    /// A call to an external system's operation (client): `Domain.external System.op`.
    External {
        /// The external system: `FraudCheck`.
        system: Name,
        /// The operation called: `score`.
        operation: Name,
    },
    /// A query answering one request.
    Query(Name),
    /// A view's or a stream's validator judging a client's read:
    /// `Domain.validate AccountSummary` (Model.ts).
    Validate(Name),
    /// A rewrite run on one instance (client): `Domain.rewrite A.R`.
    Rewrite {
        /// The aggregate whose instance is rewritten.
        aggregate: Name,
        /// The rewrite run.
        rewrite: Name,
    },
    /// A compaction run on one instance (client): `Domain.compact A.C`.
    Compact {
        /// The aggregate whose instance is compacted.
        aggregate: Name,
        /// The compaction run.
        compaction: Name,
    },
    /// A compaction's `archive` of what it replaces: `Domain.compaction C`.
    Compaction(Name),
}

impl fmt::Display for SpanName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SpanName::Send(decider) => write!(f, "Domain.send {decider}"),
            SpanName::Decide(decider) => write!(f, "Domain.decide {decider}"),
            SpanName::Receipt { aggregate, command } => {
                write!(f, "Domain.receipt {aggregate}.{command}")
            }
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
            SpanName::Validate(read) => write!(f, "Domain.validate {read}"),
            SpanName::Rewrite { aggregate, rewrite } => {
                write!(f, "Domain.rewrite {aggregate}.{rewrite}")
            }
            SpanName::Compact { aggregate, compaction } => {
                write!(f, "Domain.compact {aggregate}.{compaction}")
            }
            SpanName::Compaction(compaction) => write!(f, "Domain.compaction {compaction}"),
        }
    }
}

/// The error returned when parsing a [`SpanName`] via [`FromStr`] fails.
///
/// # Examples
///
/// ```
/// use alchemy_domain_test::telemetry::{ParseSpanNameError, SpanName};
///
/// let err: ParseSpanNameError = "not a span".parse::<SpanName>().unwrap_err();
/// assert_eq!(err.input(), "not a span");
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParseSpanNameError {
    input: String,
}

impl ParseSpanNameError {
    /// The text that could not be parsed as a [`SpanName`].
    #[must_use]
    pub fn input(&self) -> &str {
        &self.input
    }
}

impl fmt::Display for ParseSpanNameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?} is not a domain span name", self.input)
    }
}

impl std::error::Error for ParseSpanNameError {}

impl SpanName {
    /// The send span of command `C` on aggregate `A`: `Domain.send A.C`.
    #[must_use]
    pub const fn send<A: Aggregate, C: Command>() -> SpanName {
        SpanName::Send(Decider::Aggregate {
            aggregate: Name::of_static(A::NAME),
            command: Name::of_static(C::NAME),
        })
    }

    /// The send span of decision `D`: `Domain.send D`.
    #[must_use]
    pub const fn send_decision<D: Decision>() -> SpanName {
        SpanName::Send(Decider::Decision(Name::of_static(<D::Command as Block>::NAME)))
    }

    /// The decide span of command `C` on aggregate `A`: `Domain.decide A.C`.
    #[must_use]
    pub const fn decide<A: Aggregate, C: Command>() -> SpanName {
        SpanName::Decide(Decider::Aggregate {
            aggregate: Name::of_static(A::NAME),
            command: Name::of_static(C::NAME),
        })
    }

    /// The decide span of decision `D`: `Domain.decide D`.
    #[must_use]
    pub const fn decide_decision<D: Decision>() -> SpanName {
        SpanName::Decide(Decider::Decision(Name::of_static(<D::Command as Block>::NAME)))
    }

    /// The receipt lookup span of command `C` on aggregate `A`: `Domain.receipt A.C`.
    #[must_use]
    pub const fn receipt<A: Aggregate, C: Command>() -> SpanName {
        SpanName::Receipt { aggregate: Name::of_static(A::NAME), command: Name::of_static(C::NAME) }
    }

    /// The schedule span of command `C` on aggregate `A`: `Domain.schedule A.C`.
    #[must_use]
    pub const fn schedule<A: Aggregate, C: Command>() -> SpanName {
        SpanName::Schedule {
            aggregate: Name::of_static(A::NAME),
            command: Name::of_static(C::NAME),
        }
    }

    /// The unschedule span of aggregate `A`: `Domain.unschedule A`.
    #[must_use]
    pub const fn unschedule<A: Aggregate>() -> SpanName {
        SpanName::Unschedule { aggregate: Name::of_static(A::NAME) }
    }

    /// The policy span of `P`: `Domain.policy P`.
    #[must_use]
    pub const fn policy<P: Policy>() -> SpanName {
        SpanName::Policy(Name::of_static(P::NAME))
    }

    /// The view span of `V`: `Domain.view V`.
    #[must_use]
    pub const fn view<V: View>() -> SpanName {
        SpanName::View(Name::of_static(V::NAME))
    }

    /// The projection span of `P`: `Domain.projection P`.
    #[must_use]
    pub const fn projection<P: Projection>() -> SpanName {
        SpanName::Projection(Name::of_static(P::NAME))
    }

    /// The saga span of `S`: `Domain.saga S`.
    #[must_use]
    pub const fn saga<S: Saga>() -> SpanName {
        SpanName::Saga(Name::of_static(S::NAME))
    }

    /// The external call span of operation `O`: `Domain.external System.operation`.
    #[must_use]
    pub const fn external<O: Operation>() -> SpanName {
        SpanName::External {
            system: Name::of_static(O::SYSTEM),
            operation: Name::of_static(O::NAME),
        }
    }

    /// The query span of `Q`: `Domain.query Q`.
    #[must_use]
    pub const fn query<Q: Query>() -> SpanName {
        SpanName::Query(Name::of_static(Q::NAME))
    }

    /// The read-validation span of a view or stream `B`: `Domain.validate B`.
    #[must_use]
    pub const fn validate<B: Block>() -> SpanName {
        SpanName::Validate(Name::of_static(B::NAME))
    }

    /// The rewrite span of `R` on its aggregate: `Domain.rewrite A.R`.
    #[must_use]
    pub const fn rewrite<R: Rewrite>() -> SpanName {
        SpanName::Rewrite {
            aggregate: Name::of_static(<R::Aggregate as Block>::NAME),
            rewrite: Name::of_static(R::NAME),
        }
    }

    /// The compact span of `C` on its aggregate: `Domain.compact A.C`.
    #[must_use]
    pub const fn compact<C: Compaction>() -> SpanName {
        SpanName::Compact {
            aggregate: Name::of_static(<C::Aggregate as Block>::NAME),
            compaction: Name::of_static(C::NAME),
        }
    }

    /// The compaction archive span of `C`: `Domain.compaction C`.
    #[must_use]
    pub const fn compaction<C: Compaction>() -> SpanName {
        SpanName::Compaction(Name::of_static(C::NAME))
    }

    /// The span name a text reads, as its `Display` writes it
    /// (`Domain.decide Wallet.Debit`): `None` for a text no span is named.
    #[must_use]
    pub fn parse(text: &str) -> Option<SpanName> {
        let (kind, rest) = text.strip_prefix("Domain.")?.split_once(' ')?;
        let one = || Name::new(rest);
        let two =
            || rest.split_once('.').map(|(first, second)| (Name::new(first), Name::new(second)));
        let decider = || match two() {
            Some((aggregate, command)) => Decider::Aggregate { aggregate, command },
            None => Decider::Decision(one()),
        };
        Some(match kind {
            "send" => SpanName::Send(decider()),
            "decide" => SpanName::Decide(decider()),
            "receipt" => {
                let (aggregate, command) = two()?;
                SpanName::Receipt { aggregate, command }
            }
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
            "validate" => SpanName::Validate(one()),
            "rewrite" => {
                let (aggregate, rewrite) = two()?;
                SpanName::Rewrite { aggregate, rewrite }
            }
            "compact" => {
                let (aggregate, compaction) = two()?;
                SpanName::Compact { aggregate, compaction }
            }
            "compaction" => SpanName::Compaction(one()),
            _ => return None,
        })
    }
}

impl FromStr for SpanName {
    type Err = ParseSpanNameError;

    fn from_str(text: &str) -> Result<SpanName, ParseSpanNameError> {
        SpanName::parse(text).ok_or_else(|| ParseSpanNameError { input: text.to_string() })
    }
}

#[cfg(test)]
mod tests {
    use super::{Decider, SpanName};
    use crate::block::Name;

    #[test]
    fn every_span_name_parses_back_from_its_display() {
        let n = Name::new;
        let names = [
            SpanName::Send(Decider::Aggregate { aggregate: n("Wallet"), command: n("Debit") }),
            SpanName::Send(Decider::Decision(n("Transfer"))),
            SpanName::Decide(Decider::Aggregate { aggregate: n("Wallet"), command: n("Debit") }),
            SpanName::Decide(Decider::Decision(n("Transfer"))),
            SpanName::Receipt { aggregate: n("Wallet"), command: n("Debit") },
            SpanName::Schedule { aggregate: n("Wallet"), command: n("Expire") },
            SpanName::Unschedule { aggregate: n("Wallet") },
            SpanName::Policy(n("Audit")),
            SpanName::View(n("Balance")),
            SpanName::Projection(n("Ledger")),
            SpanName::Saga(n("Payout")),
            SpanName::External { system: n("Scorer"), operation: n("score") },
            SpanName::Query(n("Statement")),
            SpanName::Rewrite { aggregate: n("Wallet"), rewrite: n("Rename") },
            SpanName::Compact { aggregate: n("Wallet"), compaction: n("BringForward") },
            SpanName::Compaction(n("BringForward")),
        ];
        for name in names {
            assert_eq!(SpanName::parse(&name.to_string()), Some(name.clone()));
            assert_eq!(name.to_string().parse::<SpanName>(), Ok(name));
        }
        for text in [
            "Domain.sent Wallet.Debit",
            "Domain.receipt Wallet",
            "Domain.schedule Wallet",
            "Wallet.Debit",
        ] {
            assert_eq!(SpanName::parse(text), None, "{text}");
            assert!(text.parse::<SpanName>().is_err(), "{text}");
        }
    }
}
