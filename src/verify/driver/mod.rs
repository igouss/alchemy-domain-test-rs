//! Verifying a system behind a driver: [`Verify::driver`].

mod counterexample;
mod report;
mod runs;
mod sequence;
mod sessions;

use crate::RequestContext;
use crate::block::Name;
use crate::driver::Driver;
use crate::dynamic::{Key, Val};
use crate::query::{PageOptions, PagedQuery, Query};
use crate::story::{AsProvided, Probe, ProbeCheck, Violation, as_provided};

use super::contexts::Contexts;
use super::search::{Bounds, Verifiable};
use super::{NotVerified, Report};
use crate::Verify;
use runs::{Compared, DriverRuns};

impl Verify {
    /// Verify a system behind a driver, event-sourced or not: see [`OfDriver`].
    pub fn driver<D: Driver>(driver: &D) -> Verify<OfDriver<'_, D>> {
        Verify {
            preamble: Vec::new(),
            actions: Vec::new(),
            bounds: Bounds::default(),
            of: OfDriver {
                system: driver,
                reference: NoReference,
                contexts: Contexts::default(),
                invariants: Vec::new(),
            },
        }
    }
}

/// Marker for [`OfDriver`] when verifying a driver without a reference.
#[derive(Debug)]
pub struct NoReference;

/// A reference driver and the probe queries asked of both it and the system
/// under test, produced by [`Verify::conforms_to`].
pub struct WithReference<'a, R> {
    pub(super) driver: &'a R,
    pub(super) probes: Vec<Probed>,
}

impl<R> std::fmt::Debug for WithReference<'_, R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WithReference").field("probes", &self.probes.len()).finish_non_exhaustive()
    }
}

/// What a verification of a system behind a [`Driver`] is given besides
/// its commands: [`Verify::driver`] runs bounded sequences of the commands
/// its callers can send against it, each on a fresh session, and looks for
/// one that breaks what it must keep.
///
/// What it keeps is said only through what a client observes, so it holds
/// of any driver of the system, event-sourced or not:
///
/// - each **invariant** given ([`Verify::invariant`]): a named check
///   that reads the system through its queries ([`Probe`]), checked on the
///   fresh session and after every command (and every clock move);
/// - **the system never dies**: no command, query or clock move it is
///   given ends in a defect (`Exit::Die`, a handler of the driver that
///   panics, a clock it cannot set);
/// - with a reference ([`Verify::conforms_to`]), **the system
///   answers as its reference does**: every command is sent to both, and
///   their replies and rejections must be equal, as must the answers of
///   the probe queries given ([`Verify::probe`]), asked of both on
///   the fresh sessions and after every command; and **the reference never
///   dies**, which a reference that does is not one.
///
/// The search runs every sequence of up to `depth` commands, by increasing
/// length, so the first sequence it finds that breaks a property is a
/// shortest one; then seeded random walks of `walk_length` commands. A
/// walk that breaks a property no sequence up to `depth` breaks is shrunk
/// before it is reported: its commands are left out, a half, a quarter, ...
/// then one at a time, as long as what is left still breaks it, until none
/// can be (each try on fresh sessions). The same seed runs the same walks,
/// and gives the same report.
///
/// A death ends its sequence, as a divergence ends the comparison (the
/// sequence goes on against the system alone, for its invariants). It
/// always fails the verification, as a death a sequence reaches fails a model's.
///
/// Each property broken is reported with the shortest sequence found that
/// breaks it, as the steps of a [`Story`](crate::Story) to paste and run
/// ([`Breach::sequence`](super::Breach::sequence)): each command with what the system replied,
/// and the step that fails: the invariant's
/// [`holds_as_provided`](crate::Story::holds_as_provided), or the command that died. For a divergence, it says what the reference
/// answered: it passes against the reference and fails against the system.
///
/// # Examples
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::story::{AsProvided, Probe, Violation};
/// # use bank_domain::*;
/// # use alchemy_domain_test::DefinitionError;
/// #[story]
/// async fn the_total_is_never_negative(
///     probe: &mut Probe<'_, AsProvided>,
/// ) -> Result<(), Violation> {
///     let total = probe.query(AccountTotal, ForAccount { account: "a-1" }).await?;
///     if total.total < 0 {
///         return Err(Violation::new(format!("the total is {:?}", total.total)));
///     }
///     Ok(())
/// }
///
/// #[story]
/// fn main() -> Result<(), DefinitionError> {
///     Verify::driver(&InMemory::new(bank()?))
///         .provide(CurrentActor::Customer("sam"))
///         .commands([
///             act(DepositMoney { account_id: "a-1", amount: 50 }),
///             act(WithdrawMoney { account_id: "a-1", amount: 30 }),
///         ])
///         .invariant("TheTotalIsNeverNegative", the_total_is_never_negative)
///         .depth(3)
///         .walks(20, 6)
///         .check();
///     Ok(())
/// }
/// ```
///
/// `Ref` is [`NoReference`], or [`WithReference`] after calling [`Verify::conforms_to`].
pub struct OfDriver<'a, D, Ref = NoReference> {
    system: &'a D,
    reference: Ref,
    contexts: Contexts,
    invariants: Vec<Claim>,
}

impl<D, Ref> std::fmt::Debug for OfDriver<'_, D, Ref> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OfDriver").finish_non_exhaustive()
    }
}

pub(crate) struct Claim {
    pub(super) name: Name,
    pub(super) check: ProbeCheck,
}

/// A query asked of the system and its reference, to compare their answers.
#[derive(Clone)]
pub(crate) struct Probed {
    pub(super) query: Key,
    pub(super) input: Val,
    /// The page asked for: `None` for a query's first page at its default size.
    pub(super) page: Option<PageOptions>,
}

impl<D: Driver, Ref> Verify<OfDriver<'_, D, Ref>> {
    /// A value of a request context the system is sent (who is calling), as a
    /// story's `provide`: what a story can provide, so the story of each
    /// counterexample pastes. A driver that declares its
    /// commands' request contexts sends each act with each value given of
    /// each context its command declares, as a model's verification does,
    /// and fails, sent with none, as it does. What a sequence sends with
    /// is what a story carries: the first value given of each context, as
    /// one value, then the values the last command that declares a context
    /// was sent with; every query, check and command that declares none is
    /// sent with those, and a counterexample provides each before the step
    /// that is sent with it. Another driver sends everything with the last
    /// value given of each type, which each counterexample provides first.
    pub fn provide<T: RequestContext>(mut self, context: T) -> Self {
        self.of.contexts.add(context);
        self
    }

    /// What the system must hold, named: an `async` closure (or `async fn`)
    /// that asks the system's queries through a [`Probe`] and says why not
    /// with a [`Violation`]. It is checked on every fresh session and after every
    /// command, so it must only ask. Its probe is a [`Probe<'_, AsProvided>`](AsProvided):
    /// it asks with the values provided last, and a query of a context they
    /// lack dies, as the system does. The same check is a story's
    /// [`holds_as_provided`](crate::Story::holds_as_provided) step,
    /// which its counterexample ends with.
    ///
    /// ```
    /// # use alchemy_domain_test::prelude::*;
    /// # use bank_domain::*;
    /// # use alchemy_domain_test::DefinitionError;
    /// #[story]
    /// fn main() -> Result<(), DefinitionError> {
    ///     Verify::driver(&InMemory::new(bank()?))
    ///         .provide(CurrentActor::Customer("sam"))
    ///         .commands([act(DepositMoney { account_id: "a-1", amount: 50 })])
    ///         .invariant("ATotalIsAnswered", async |probe| {
    ///             probe.query(AccountTotal, ForAccount { account: "a-1" }).await?;
    ///             Ok(())
    ///         })
    ///         .walks(0, 0)
    ///         .check();
    ///     Ok(())
    /// }
    /// ```
    pub fn invariant(
        mut self,
        name: impl Into<Name>,
        check: impl AsyncFn(&mut Probe<'_, AsProvided>) -> Result<(), Violation> + 'static,
    ) -> Self {
        let check = as_provided(check);
        self.of.invariants.push(Claim { name: name.into(), check });
        self
    }
}

impl<'a, D: Driver> Verify<OfDriver<'a, D>> {
    /// Compare the system with a reference: another driver of the same
    /// system (the model it is meant to behave as, in memory: an
    /// [`InMemory`](crate::InMemory)
    /// is meant to behave as, say). Every command goes to both, and so does
    /// every clock move; they must answer it the same, as they must each
    /// query given with [`probe`](Verify::probe).
    pub fn conforms_to<R: Driver>(
        self,
        reference: &'a R,
    ) -> Verify<OfDriver<'a, D, WithReference<'a, R>>> {
        let OfDriver { system, contexts, invariants, .. } = self.of;
        Verify {
            preamble: self.preamble,
            actions: self.actions,
            bounds: self.bounds,
            of: OfDriver {
                system,
                reference: WithReference { driver: reference, probes: Vec::new() },
                contexts,
                invariants,
            },
        }
    }
}

impl<'a, D: Driver, R: Driver> Verify<OfDriver<'a, D, WithReference<'a, R>>> {
    /// Ask the query `Q` of both, on the fresh sessions and after every
    /// command: their answers (or rejections) must be equal. A paged query
    /// answers its first page, at its default size.
    pub fn probe<Q: Query>(mut self, _: Q, input: impl Into<Q::Input>) -> Self {
        self.of.reference.probes.push(Probed {
            query: Key::query::<Q>(),
            input: Val::new(input.into()),
            page: None,
        });
        self
    }

    /// Ask the paged query `Q` of both for one page, as [`probe`](Self::probe) does.
    pub fn probe_page<Q: PagedQuery>(
        mut self,
        _: Q,
        input: impl Into<Q::Input>,
        page: PageOptions,
    ) -> Self {
        self.of.reference.probes.push(Probed {
            query: Key::query::<Q>(),
            input: Val::new(input.into()),
            page: Some(page),
        });
        self
    }
}

impl<D: Driver, Ref: Compared<D>> Verifiable for OfDriver<'_, D, Ref> {
    async fn verify(verify: Verify<Self>) -> Result<Report, NotVerified> {
        let of = &verify.of;
        DriverRuns::verify(
            of.system,
            of.reference.compared(),
            &verify.preamble,
            &verify.actions,
            &of.contexts,
            &of.invariants,
            &verify.bounds,
        )
        .await
    }

    async fn verify_trace(
        verify: &Verify<Self>,
        actions: &[super::Action],
    ) -> Result<Report, NotVerified> {
        let of = &verify.of;
        DriverRuns::verify_trace(
            of.system,
            of.reference.compared(),
            &verify.preamble,
            actions,
            &of.contexts,
            &of.invariants,
            &verify.bounds,
        )
        .await
    }
}
