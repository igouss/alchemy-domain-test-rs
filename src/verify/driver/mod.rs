//! Verifying a system behind a driver: [`Verify::driver`].

mod counterexample;
mod report;
mod runs;
mod sequence;

pub use report::{Answered, Breach, DriverReport, Held, Property, PropertyReport};

use crate::context::RequestContext;
use crate::driver::Driver;
use crate::dynamic::{Key, Name, Val};
use crate::query::{PageOptions, PagedQuery, Query};
use crate::story::{AsProvided, Probe, ProbeCheck, Violation, as_provided};

use super::contexts::Contexts;
use super::search::{Bounds, Verifiable};
use super::{NotVerified, Verify};
use runs::{Compared, DriverRuns};

impl Verify {
    /// Verify a system behind a driver, event-sourced or not: see [`OfDriver`].
    pub fn driver<D: Driver>(driver: &D) -> Verify<OfDriver<'_, D>> {
        Verify {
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
/// always fails the verification: [`Deaths`](super::Deaths) is about the
/// deaths a prover finds, and a sequence that reaches one fails a model's
/// verification whatever it says, as it does here.
///
/// Each property broken is reported with the shortest sequence found that
/// breaks it, as a [`Story`](crate::story::Story) to paste and run
/// ([`Breach::story`]): each command with what the system replied, and
/// the step that fails: the invariant's [`holds`](crate::story::Story::holds),
/// or the command that died. For a divergence, it says what the reference
/// answered: it passes against the reference and fails against the system.
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::story::{AsProvided, Probe, Violation};
/// # use bank_domain::*;
/// # use alchemy_domain_test::model::DefinitionError;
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
/// `Reference` is [`NoReference`], or the [`Reference`] `conforms_to` names.
pub struct OfDriver<'a, D, Reference = NoReference> {
    system: &'a D,
    reference: Reference,
    contexts: Contexts,
    invariants: Vec<Claim>,
}

impl<D, Reference> std::fmt::Debug for OfDriver<'_, D, Reference> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OfDriver").finish_non_exhaustive()
    }
}

/// A driver verification with no reference: its invariants, and that the
/// system never dies.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoReference;

/// The reference a driver verification compares the system with, and the
/// queries it asks of both.
pub struct Reference<'a, R> {
    driver: &'a R,
    probes: Vec<Probed>,
}

impl<R> std::fmt::Debug for Reference<'_, R> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reference").finish_non_exhaustive()
    }
}

/// An invariant, by its name.
pub(crate) struct Claim {
    name: Name,
    check: ProbeCheck,
}

/// A query asked of the system and its reference, to compare their answers.
#[derive(Clone)]
pub(crate) struct Probed {
    query: Key,
    input: Val,
    /// The page asked for: `None` for a query's first page at its default size.
    page: Option<PageOptions>,
}

impl<D: Driver, Ref> Verify<OfDriver<'_, D, Ref>> {
    /// A value of a request context the system is sent (who is calling), as a
    /// story's `provide`: what a story can provide, so the story of each
    /// counterexample pastes. A driver that [declares](Driver::declares) its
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
    /// [`holds`](crate::story::Story::holds) step, which its counterexample
    /// ends with: a check both run is generic over what its probe carries
    /// (see [`AsProvided`]).
    ///
    /// ```
    /// # use alchemy_domain_test::prelude::*;
    /// # use bank_domain::*;
    /// # use alchemy_domain_test::model::DefinitionError;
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
        name: &str,
        check: impl AsyncFn(&mut Probe<'_, AsProvided>) -> Result<(), Violation> + 'static,
    ) -> Self {
        let check = as_provided(check);
        self.of.invariants.push(Claim { name: Name::new(name), check });
        self
    }
}

impl<'a, D: Driver> Verify<OfDriver<'a, D>> {
    /// Compare the system with a reference: another driver of the same
    /// system (the model it is meant to behave as, in memory: an
    /// [`InMemory`](crate::driver::InMemory)
    /// is meant to behave as, say). Every command goes to both, and so does
    /// every clock move; they must answer it the same, as they must each
    /// query given with [`probe`](Verify::probe).
    pub fn conforms_to<R: Driver>(
        self,
        reference: &'a R,
    ) -> Verify<OfDriver<'a, D, Reference<'a, R>>> {
        let OfDriver { system, contexts, invariants, .. } = self.of;
        Verify {
            actions: self.actions,
            bounds: self.bounds,
            of: OfDriver {
                system,
                reference: Reference { driver: reference, probes: Vec::new() },
                contexts,
                invariants,
            },
        }
    }
}

impl<'a, D: Driver, R: Driver> Verify<OfDriver<'a, D, Reference<'a, R>>> {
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
    type Report = DriverReport;

    async fn verify(verify: Verify<Self>) -> Result<DriverReport, NotVerified<DriverReport>> {
        let of = &verify.of;
        let compared = of.reference.compared();
        let runs =
            DriverRuns::new(of.system, compared, &verify.actions, &of.contexts, &of.invariants);
        runs.verify(&verify.bounds).await
    }
}
