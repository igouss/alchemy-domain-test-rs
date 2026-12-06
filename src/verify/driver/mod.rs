//! Verifying a system behind a driver: [`DriverVerify`].

mod counterexample;
mod report;
mod search;
mod sequence;

pub use report::{Answered, Breach, DriverReport, Found, Held, Property, PropertyReport};

use crate::driver::{Driver, QueryRef};
use crate::dynamic::{Name, ServiceKey, Val};
use crate::message::short_type_name;
use crate::query::{PageOptions, PagedQuery, Query};
use crate::runtime::block_on;
use crate::spec::dyn_spec::DynSpec;
use crate::spec::probe::{Probe, ProbeCheck, probe_check};
use std::fmt::Debug;

use super::search::Bounds;
use super::{Action, NotVerified, Verify};
use search::Search;

impl Verify {
    /// Verify a system behind a driver, event-sourced or not: see
    /// [`DriverVerify`].
    pub fn driver<D: Driver>(driver: &D) -> DriverVerify<'_, D> {
        DriverVerify {
            system: driver,
            reference: NoReference,
            settings: Settings {
                actions: Vec::new(),
                provided: DynSpec::new(),
                invariants: Vec::new(),
                bounds: Bounds::default(),
            },
        }
    }
}

/// A verification of a system behind a [`Driver`]: it runs bounded sequences of the
/// commands its callers can send against it, each on a fresh session, and
/// looks for one that breaks what it must keep.
///
/// What it keeps is said only through what a client observes, so it holds
/// of any driver of the system, event-sourced or not:
///
/// - each **invariant** given ([`DriverVerify::invariant`]): a named check
///   that reads the system through its queries ([`Probe`]), checked on the
///   fresh session and after every command (and every clock move);
/// - **the system never dies**: no command, query or clock move it is
///   given ends in a defect (`Exit::Die`, a handler of the driver that
///   panics, a clock it cannot set);
/// - with a reference ([`DriverVerify::conforms_to`]), **the system
///   answers as its reference does**: every command is sent to both, and
///   their replies and rejections must be equal, as must the answers of
///   the probe queries given ([`DriverVerify::probe`]), asked of both on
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
/// breaks it, as a [`Spec`](crate::spec::Spec) to paste and run
/// ([`Breach::spec`]): each command with what the system replied, and
/// the step that fails: the invariant's [`holds`](crate::spec::Spec::holds),
/// or the command that died. For a divergence, it says what the reference
/// answered: it passes against the reference and fails against the system.
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::spec::Probe;
/// # use bank_domain::*;
/// async fn the_total_is_never_negative(probe: &mut Probe<'_>) -> Result<(), String> {
///     let total = probe.query::<AccountTotal>(ForAccount { account: "a-1".into() }).await?;
///     (total.total >= 0).then_some(()).ok_or(format!("the total is {:?}", total.total))
/// }
///
/// Verify::driver(&HostDriver::new(bank()))
///     .commands([
///         act(DepositMoney { account_id: "a-1".into(), amount: 50.into() }),
///         act(WithdrawMoney { account_id: "a-1".into(), amount: 30.into() }),
///     ])
///     .invariant("TheTotalIsNeverNegative", the_total_is_never_negative)
///     .depth(3)
///     .walks(20, 6)
///     .check();
/// ```
///
/// `Reference` is [`NoReference`], or the [`Reference`] `conforms_to` names.
#[must_use = "nothing is verified until it is run: end it with .check()"]
pub struct DriverVerify<'a, D, Reference = NoReference> {
    system: &'a D,
    reference: Reference,
    settings: Settings,
}

impl<D, Reference> std::fmt::Debug for DriverVerify<'_, D, Reference> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DriverVerify").finish_non_exhaustive()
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

/// What a verification is given, whatever it compares the system with.
pub(crate) struct Settings {
    actions: Vec<Action>,
    /// The services provided, as the steps that provide them.
    provided: DynSpec,
    invariants: Vec<Claim>,
    bounds: Bounds,
}

/// An invariant, by its name.
pub(crate) struct Claim {
    name: Name,
    check: ProbeCheck,
}

/// A query asked of the system and its reference, to compare their answers.
#[derive(Clone)]
pub(crate) struct Probed {
    query: QueryRef,
    input: Val,
    /// The page asked for: `None` for a query's first page at its default size.
    page: Option<PageOptions>,
}

impl<D: Driver, Ref> DriverVerify<'_, D, Ref> {
    /// The commands callers can send: a sequence is made of these. A
    /// command sent `at` a time ([`Action::at`]) moves the clock there
    /// first, on the system and its reference, unless a command of the
    /// sequence was sent at that time or later: a sequence's clock only
    /// moves forward. A driver that cannot set its clock dies there.
    pub fn commands(mut self, actions: impl IntoIterator<Item = Action>) -> Self {
        self.settings.actions.extend(actions);
        self
    }

    /// A service every command and query is sent with (who is calling), as
    /// a spec's `provide`: each counterexample provides it first.
    pub fn provide<T: Debug + 'static>(mut self, service: T) -> Self {
        let provided = std::mem::take(&mut self.settings.provided);
        self.settings.provided = provided.provide_on(
            Name::of_static(short_type_name::<T>()),
            ServiceKey::of::<T>(),
            service,
        );
        self
    }

    /// What the system must hold, named: an `async` closure (or `async fn`)
    /// that asks the system's queries through a [`Probe`] and says why not
    /// with `Err`. It is checked on every fresh session and after every
    /// command, so it must only ask. The same check is a spec's
    /// [`holds`](crate::spec::Spec::holds) step, which its counterexample
    /// ends with.
    pub fn invariant(
        mut self,
        name: &str,
        check: impl AsyncFn(&mut Probe<'_>) -> Result<(), String> + 'static,
    ) -> Self {
        self.settings.invariants.push(Claim {
            name: Name::new(name),
            check: probe_check(check),
        });
        self
    }

    /// The most commands in a sequence that is run with every other. Default 2.
    pub fn depth(mut self, depth: usize) -> Self {
        self.settings.bounds.depth = depth;
        self
    }

    /// The most sequences of up to `depth` commands to run before
    /// stopping. Default 100000. Walks, and the runs that shrink what a
    /// walk found, are not counted against it.
    pub fn budget(mut self, budget: usize) -> Self {
        self.settings.bounds.budget = budget;
        self
    }

    /// Longer sequences to run after every short one, each of commands
    /// picked at random. Default: 200 of 12 commands. `walks(0, _)` runs none.
    pub fn walks(mut self, count: usize, length: usize) -> Self {
        self.settings.bounds.walks = count;
        self.settings.bounds.walk_length = length;
        self
    }

    /// The seed of the walks: the same seed picks the same walks.
    pub fn seed(mut self, seed: u64) -> Self {
        self.settings.bounds.seed = seed;
        self
    }
}

impl<'a, D: Driver> DriverVerify<'a, D, NoReference> {
    /// Compare the system with a reference: another driver of the same
    /// system (a [`HostDriver`](crate::driver::HostDriver) of the model it
    /// is meant to behave as, say). Every command goes to both, and so does
    /// every clock move; they must answer it the same, as they must each
    /// query given with [`probe`](DriverVerify::probe).
    pub fn conforms_to<R: Driver>(self, reference: &'a R) -> DriverVerify<'a, D, Reference<'a, R>> {
        DriverVerify {
            system: self.system,
            reference: Reference {
                driver: reference,
                probes: Vec::new(),
            },
            settings: self.settings,
        }
    }

    /// Verify, awaiting what the driver awaits.
    ///
    /// # Errors
    /// Each property a sequence breaks, or what of the check was not done.
    pub async fn run_async(self) -> Result<DriverReport, NotVerified<DriverReport>> {
        Search::<D, D>::new(self.system, None, &[], &self.settings)
            .run()
            .await
    }

    /// Verify on this thread: the report, or how the system is not verified.
    ///
    /// # Errors
    /// As [`run_async`](Self::run_async).
    pub fn run(self) -> Result<DriverReport, NotVerified<DriverReport>> {
        block_on(self.run_async())
    }

    /// Verify on this thread, and panic with the report if the system is not verified.
    ///
    /// # Panics
    /// When the system is not verified.
    #[track_caller]
    pub fn check(self) {
        if let Err(not) = self.run() {
            panic!("\n{not}\n");
        }
    }
}

impl<'a, D: Driver, R: Driver> DriverVerify<'a, D, Reference<'a, R>> {
    /// Ask the query `Q` of both, on the fresh sessions and after every
    /// command: their answers (or rejections) must be equal. A paged query
    /// answers its first page, at its default size.
    pub fn probe<Q: Query>(mut self, input: Q::Input) -> Self {
        self.reference.probes.push(Probed {
            query: QueryRef::of::<Q>(),
            input: Val::new(input),
            page: None,
        });
        self
    }

    /// Ask the paged query `Q` of both for one page, as [`probe`](Self::probe) does.
    pub fn probe_page<Q: PagedQuery>(mut self, input: Q::Input, page: PageOptions) -> Self {
        self.reference.probes.push(Probed {
            query: QueryRef::of::<Q>(),
            input: Val::new(input),
            page: Some(page),
        });
        self
    }

    /// Verify, awaiting what the drivers await.
    ///
    /// # Errors
    /// Each property a sequence breaks, or what of the check was not done.
    pub async fn run_async(self) -> Result<DriverReport, NotVerified<DriverReport>> {
        let reference = &self.reference;
        Search::new(
            self.system,
            Some(reference.driver),
            &reference.probes,
            &self.settings,
        )
        .run()
        .await
    }

    /// Verify on this thread: the report, or how the system is not verified.
    ///
    /// # Errors
    /// As [`run_async`](Self::run_async).
    pub fn run(self) -> Result<DriverReport, NotVerified<DriverReport>> {
        block_on(self.run_async())
    }

    /// Verify on this thread, and panic with the report if the system is not verified.
    ///
    /// # Panics
    /// When the system is not verified.
    #[track_caller]
    pub fn check(self) {
        if let Err(not) = self.run() {
            panic!("\n{not}\n");
        }
    }
}
