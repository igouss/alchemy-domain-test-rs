//! Projections: what a model hands outside itself. A projection consumes
//! events into a store it owns (a table, an index, a [`Stream`]), one input
//! at a time, in order per key, and never sends commands: replaying it must
//! never act on the world again.
//!
//! Ported from upstream's Projection.ts, run as InMemory.ts runs it in a
//! story: a projection is a read, which orders nothing.
//!
//! # Examples
//!
//! A projection that writes each account's balance to a stream, which a
//! client reads by key:
//!
//! ```
//! # use alchemy_domain_test::prelude::*;
//! # use alchemy_domain_test::DefinitionError;
//! # use bank_domain::{Account, AccountEvent};
//! use alchemy_domain_test::message::Variants;
//! use alchemy_domain_test::projection::{Projection, Projects};
//! use alchemy_domain_test::stream::{Stream, StreamWrites};
//!
//! #[derive(Clone, Debug, PartialEq, Message)]
//! struct BalanceChanged { balance: Int }
//!
//! #[derive(Debug, Stream)]
//! #[stream(event = BalanceChanged)]
//! struct Balances;
//!
//! #[derive(Debug, Projection)]
//! #[projection(sources(Account), writes(Balances))]
//! struct BalanceFeed;
//!
//! impl Projects<Account> for BalanceFeed {
//!     const ON: Variants<AccountEvent> = variants![AccountEvent::MoneyDeposited, AccountEvent::MoneyWithdrawn];
//!
//!     fn project(&self, input: &Fold<'_, Account>, writes: &mut StreamWrites) -> Result<(), Defect> {
//!         if let AccountEvent::MoneyDeposited { balance_after, .. }
//!         | AccountEvent::MoneyWithdrawn { balance_after, .. } = input.event
//!         {
//!             writes.append(Balances, BalanceChanged { balance: *balance_after });
//!         }
//!         Ok(())
//!     }
//! }
//!
//! #[story]
//! fn main() -> Result<(), DefinitionError> {
//!     let bank = Model::builder("Bank").aggregate(Account).projection(|_| BalanceFeed).stream(Balances);
//!     Story::new()
//!         .given(&Account::at("a-1"), [
//!             AccountEvent::AccountOpened { customer_id: "c-1", owner: "sam", tax_id: "t-1" },
//!             AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 },
//!         ])
//!         .peek(Balances, "a-1", BalanceChanged { balance: 100 })
//!         .check_on(&InMemory::new(bank.build()?));
//!     Ok(())
//! }
//! ```

use crate::Block;
use crate::Defect;
use crate::Envelope;
use crate::Fold;
use crate::aggregate::Ref;
use crate::block::Name;
use crate::block::list::tuples;
use crate::definition::DefinitionProblem;
use crate::dynamic::{
    DeliveryVal, Fault, InputVal, ProjectionHandler, ProjectionSourceSpec, ProjectionSpec,
    Rewriter, RewrittenVal, StreamSpec,
};
use crate::message::{Variants, typed};
use crate::resources::Resources;
use crate::stream::{Stream, StreamWrites, stream_spec};
use crate::view::{Source, To, parts};
use std::any::TypeId;
use std::rc::Rc;

/// Declares a [`Projection`](trait@Projection) as `#[projection(..)]` says:
/// the `sources` it consumes, the ones whose rewrites it follows
/// (`rewrites`, each listed in its `sources` too) and the streams it
/// `writes`; and its `name`, the type's unless it says, as its [`Block`].
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::projection::{Projection, Projects};
/// # use alchemy_domain_test::stream::StreamWrites;
/// # use bank_domain::Account;
/// /// How many events each account recorded, kept nowhere.
/// #[derive(Debug, Projection)]
/// #[projection(sources(Account))]
/// struct Tally;
///
/// impl Projects<Account> for Tally {
///     fn project(&self, _: &Fold<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
///         Ok(())
///     }
/// }
///
/// Model::builder("Bank").aggregate(Account).projection(|_| Tally);
/// ```
///
/// Its sources are a list, each a type:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::projection::Projection;
/// # use bank_domain::Account;
/// #[derive(Debug, Projection)]
/// #[projection(sources = Account)]
/// struct Tally;
/// ```
#[cfg(feature = "derive")]
pub use alchemy_domain_derive::Projection;

/// Consumes events into a store it owns: a database, a search index, or a
/// [`Stream`]. It holds its store, as a policy holds its ports, and
/// implements [`Projects`] for each source it lists.
///
/// Inputs are routed to keys and handled one at a time, in order per key.
/// Upstream runs a projection at least once per input, so its writes should
/// be idempotent (an upsert keyed by the envelope's stream and `seq` is). A
/// story hands each input over exactly once. Each run of the model (each order
/// a story explores) builds its own projection with the model's factory, so a
/// store taken from the run's [`Resources`] is that run's.
///
/// History (a story's `given`) reaches projections, as it reaches views.
///
/// [`#[derive(Projection)]`](macro@Projection) declares it from its lists.
/// See [the module's example](crate::projection#examples).
pub trait Projection: Block + Sized + 'static {
    /// The sources it consumes, each one it implements [`Projects`] for, as a
    /// tuple of up to twelve: `(Wallet,)`. What a projection consumes is a
    /// fact of its type, not of a value.
    type Sources: sealed::ProjectedBy<Self>;
    /// The ones of its `Sources` whose rewrites it follows, each one it
    /// implements [`Rewrites`] for: `()` for none.
    type Rewrites: sealed::FollowedBy<Self>;
    /// The streams it writes: `(WalletCard,)`, or `()` for none.
    type Writes: sealed::Streams;
}

/// How a projection consumes one source's events.
/// See [the module's example](crate::projection#examples).
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not project `{S}`",
    label = "`{Self}` does not implement `Projects<{S}>`",
    note = "a projection's `Sources` lists only the sources it implements `Projects` for"
)]
pub trait Projects<S: Source>: Projection {
    /// The variants of the source's events it consumes (upstream's `on`):
    /// every one, unless said otherwise:
    /// `const ON: Variants<AccountEvent> = variants![AccountEvent::Opened];`.
    /// A rewrite reaches it only through these.
    const ON: Variants<S::Event> = Variants::ALL;

    /// The keys (and routes) an input goes to, given the source's state after
    /// the event (a view's, or `()` for an aggregate): the source's id, unless
    /// said otherwise. Routes to one key share the key's position.
    fn keys(source: &Ref<S>, _event: &S::Event, _state: &S::State) -> Vec<To> {
        vec![To::key(source.id())]
    }

    /// Handle one input: write it to the store, append to the streams the
    /// projection writes (`writes.append(WalletCard, ..)`), or replace
    /// what it appended for the input (`writes.replace(WalletCard, ..)`).
    ///
    /// # Errors
    /// A defect: the story fails with `a policy or projection failed`.
    fn project(&self, input: &Fold<'_, S>, writes: &mut StreamWrites) -> Result<(), Defect>;
}

/// How a projection follows a rewrite of one source's events: upstream's
/// `rewrite` handler. A projection given events that a rewrite in the model
/// changes needs one, listed in its `Sources` and its `Rewrites`: a
/// rewrite that changes an input it was given fails the story without it.
/// See [the rewrite module's example](crate::rewrite#examples).
#[diagnostic::on_unimplemented(
    message = "`{Self}` does not follow the rewrites of `{S}`",
    label = "`{Self}` does not implement `Rewrites<{S}>`",
    note = "a projection's `Rewrites` lists only the sources it implements `Rewrites` for"
)]
pub trait Rewrites<S: Source>: Projects<S> {
    /// Follow one input the projection was given earlier, which a rewrite
    /// has since changed (its event, the state of the view it came from, or
    /// its routes to this key) or removed: overwrite a row, remove it, adjust
    /// a total, or keep it. Replace what was appended to a stream for the
    /// input with `writes.replace(WalletCard, ..)` (no events removes them),
    /// or append more for it with `writes.append(WalletCard, ..)`. Each is a
    /// new row of the key's input log, an input per route the key had or has.
    /// (An event a rewrite newly gives this key is an ordinary input, for
    /// `project`, as upstream's InMemory.ts `reviseIntake` takes it.)
    ///
    /// # Errors
    /// A defect: the story fails with `a policy or projection failed`.
    fn rewrite(&self, input: &Rewritten<'_, S>, writes: &mut StreamWrites) -> Result<(), Defect>;
}

/// One input a projection was given earlier, whose history has since been
/// rewritten (upstream's `Projection.Rewritten`).
/// See [the rewrite module's example](crate::rewrite#examples).
#[derive(Debug)]
pub struct Rewritten<'a, S: Source> {
    /// The key the input was routed to.
    pub key: &'a str,
    /// The route named in `keys` it took, if any.
    pub route: Option<&'a str>,
    /// The aggregate instance (or the view key) the event came from.
    pub source: &'a Ref<S>,
    /// Where the event was recorded, as the projection was given it.
    pub envelope: Envelope<'a>,
    /// The event as the projection was given it; `None` when the key was not
    /// given it on this route before: the rewrite moved it to this route.
    pub before: Option<&'a S::Event>,
    /// The event as it is now; `None` when the key is no longer given it on
    /// this route.
    pub after: Option<&'a S::Event>,
    /// The source's state after the event as it is now: the view's, or `()`.
    /// `None` when the event is gone.
    pub state: Option<&'a S::State>,
    /// The row's place in its key's input log, from 1: after every input the
    /// key was given before the rewrite (routes share it).
    pub position: u64,
}

struct ProjectOn<P> {
    project: ProjectFn<P>,
    rewrite: Option<RewriteFn<P>>,
}

type ProjectFn<P> = fn(&P, &InputVal<'_>, &mut StreamWrites) -> Result<(), Defect>;

type RewriteFn<P> = fn(&P, &RewrittenVal<'_>, &mut StreamWrites) -> Result<(), Defect>;

struct BoundProjection<P> {
    projection: P,
    on: Rc<[ProjectOn<P>]>,
}

impl<P: Projection> ProjectionHandler for BoundProjection<P> {
    fn project(
        &self,
        source: usize,
        input: &InputVal<'_>,
        writes: &mut StreamWrites,
    ) -> Result<Result<(), Defect>, Fault> {
        Ok((self.on[source].project)(&self.projection, input, writes))
    }

    fn rewriter(&self, source: usize) -> Option<Rewriter<'_>> {
        let rewrite = self.on[source].rewrite?;
        Some(Box::new(move |input, writes| Ok(rewrite(&self.projection, input, writes))))
    }
}

fn project_on<P: Projects<S>, S: Source>(
    projection: &P,
    input: &InputVal<'_>,
    writes: &mut StreamWrites,
) -> Result<(), Defect> {
    let (event, state) =
        parts::<S>(input.event, input.state).map_err(|fault| Defect::new(fault.to_string()))?;
    let source = Ref::new(input.source.key());
    let input = Fold {
        key: input.key,
        route: input.route,
        source: &source,
        event,
        state,
        envelope: input.envelope,
        position: input.position,
    };
    projection.project(&input, writes)
}

fn rewrite_on<P: Rewrites<S>, S: Source>(
    projection: &P,
    input: &RewrittenVal<'_>,
    writes: &mut StreamWrites,
) -> Result<(), Defect> {
    let taken = || -> Result<_, Fault> {
        Ok((
            input.before.map(|event| typed::<S::Event>(event, "an event")).transpose()?,
            input.after.map(|event| typed::<S::Event>(event, "an event")).transpose()?,
            input.state.map(|state| typed::<S::State>(state, "a source's state")).transpose()?,
        ))
    };
    let (before, after, state) = taken().map_err(|fault| Defect::new(fault.to_string()))?;
    let source = Ref::new(input.source.key());
    let input = Rewritten {
        key: input.key,
        route: input.route,
        source: &source,
        envelope: input.envelope,
        before,
        after,
        state,
        position: input.position,
    };
    projection.rewrite(&input, writes)
}

/// What the runtime reads of a projection's lists, and why no other crate
/// can implement it (the sealed-trait pattern).
pub(crate) mod sealed {
    use super::{ProjectOn, RewriteFn};
    use crate::block::Origin;
    use crate::dynamic::{ProjectionSourceSpec, StreamSpec};

    /// A projection `P`'s `Sources`: each a source `P` projects.
    #[diagnostic::on_unimplemented(
        message = "`{Self}` is not a list of sources `{P}` projects",
        label = "a projection's `Sources` is a tuple",
        note = "a projection's `Sources` is a tuple of the sources it implements `Projects` for: `(Account,)`, `(Account, Emitted<Orders>)`, up to twelve, or `()`"
    )]
    pub trait ProjectedBy<P> {
        /// Each, in order, lowered with how `P` projects it.
        fn projected() -> Projected<P>;
    }

    /// A projection `P`'s `Rewrites`: each a source whose rewrites `P` follows.
    #[diagnostic::on_unimplemented(
        message = "`{Self}` is not a list of sources whose rewrites `{P}` follows",
        label = "a projection's `Rewrites` is a tuple",
        note = "a projection's `Rewrites` is a tuple of the sources it implements `Rewrites` for, each one of its `Sources`: up to twelve, or `()`"
    )]
    pub trait FollowedBy<P> {
        /// Each, in order, with how `P` follows its rewrites.
        fn followed() -> Followed<P>;
    }

    /// A projection's `Writes`: the streams it writes.
    #[diagnostic::on_unimplemented(
        message = "`{Self}` is not a list of streams",
        label = "a projection's `Writes` lists the streams it writes",
        note = "a projection's `Writes` is a tuple of streams: `(WalletCard,)`, up to twelve, or `()`"
    )]
    pub trait Streams {
        /// Each stream, once.
        fn streams() -> Vec<StreamSpec>;
    }

    /// The sources a projection `P` consumes, and how it consumes each.
    pub struct Projected<P> {
        pub(super) sources: Vec<ProjectionSourceSpec>,
        pub(super) on: Vec<ProjectOn<P>>,
    }

    /// The sources whose rewrites a projection `P` follows (upstream's
    /// `rewrite` handler), each with how it follows them.
    pub struct Followed<P>(pub(super) Vec<(Origin, RewriteFn<P>)>);

    impl<P> std::fmt::Debug for Projected<P> {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("Projected").field("sources", &self.sources).finish_non_exhaustive()
        }
    }

    impl<P> std::fmt::Debug for Followed<P> {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            let origins = self.0.iter().map(|(origin, _)| origin);
            f.debug_list().entries(origins).finish()
        }
    }
}

fn projected<P: Projects<S>, S: Source>() -> (ProjectionSourceSpec, ProjectOn<P>) {
    let mut spec = ProjectionSourceSpec::new(S::origin()).keys(|delivered: &DeliveryVal<'_>| {
        let (event, state) = parts::<S>(delivered.event, delivered.state)?;
        let source = Ref::new(delivered.source.key());
        Ok(<P as Projects<S>>::keys(&source, event, state))
    });
    if let Some(tags) = <P as Projects<S>>::ON.tags() {
        spec = spec.on(tags);
    }
    let spec = ProjectionSourceSpec { ty: Some(S::block_type()), ..spec };
    (spec, ProjectOn { project: project_on::<P, S>, rewrite: None })
}

macro_rules! projected_by {
    ($($s:ident)*) => {
        impl<P: $(Projects<$s> +)*, $($s: Source),*> sealed::ProjectedBy<P> for ($($s,)*) {
            fn projected() -> sealed::Projected<P> {
                let (sources, on) = [$(projected::<P, $s>()),*].into_iter().unzip();
                sealed::Projected { sources, on }
            }
        }
    };
}

macro_rules! followed_by {
    ($($s:ident)*) => {
        impl<P: $(Rewrites<$s> +)*, $($s: Source),*> sealed::FollowedBy<P> for ($($s,)*) {
            fn followed() -> sealed::Followed<P> {
                sealed::Followed(vec![$(($s::origin(), rewrite_on::<P, $s> as RewriteFn<P>)),*])
            }
        }
    };
}

/// The streams a projection writes, each once: each stream has exactly one writer.
macro_rules! streams {
    ($($s:ident)*) => {
        impl<$($s: Stream),*> sealed::Streams for ($($s,)*) {
            fn streams() -> Vec<StreamSpec> {
                let mut written: Vec<StreamSpec> = Vec::new();
                for stream in [$(stream_spec::<$s>()),*] {
                    if !written.contains(&stream) {
                        written.push(stream);
                    }
                }
                written
            }
        }
    };
}

tuples!(projected_by);
tuples!(followed_by);
tuples!(streams);

pub(crate) fn projection_spec<P: Projection>(
    make: impl Fn(&mut Resources) -> P + 'static,
) -> (ProjectionSpec, Vec<DefinitionProblem>) {
    let sealed::Projected { sources, mut on } = <P::Sources as sealed::ProjectedBy<P>>::projected();
    let mut problems = Vec::new();
    for (origin, rewrite) in <P::Rewrites as sealed::FollowedBy<P>>::followed().0 {
        match sources.iter().position(|source| source.origin == origin) {
            Some(at) => on[at].rewrite = Some(rewrite),
            None => problems.push(DefinitionProblem::FollowsUnconsumed {
                projection: Name::of_static(P::NAME),
                origin,
            }),
        }
    }
    let on: Rc<[ProjectOn<P>]> = on.into();
    let projection = ProjectionSpec {
        ty: Some(TypeId::of::<P>()),
        sources,
        writes: <P::Writes as sealed::Streams>::streams(),
        ..ProjectionSpec::new(Name::of_static(P::NAME), move |resources| {
            let handler: Rc<dyn ProjectionHandler> =
                Rc::new(BoundProjection { projection: make(resources), on: on.clone() });
            Ok(handler)
        })
    };
    (projection, problems)
}
