//! A model, and its declaration: each typed block is lowered into its spec
//! as it is declared.

use crate::Aggregate;
use crate::Policy;
use crate::aggregate::aggregate_spec;
use crate::block::Name;
use crate::decision::{Decision, decision_spec};
use crate::dynamic::{ModelSpec, Related};
use crate::policy::policy_spec;
use crate::projection::{Projection, projection_spec};
use crate::query::{Answers, AnswersPages, PagedQuery, UnpagedQuery, paged_query_spec, query_spec};
use crate::read::sealed::{StreamRegistration, ViewRegistration};
use crate::rewrite::{Compaction, Compacts, Rewrite, compaction_spec, rewrite_spec};
use crate::saga::{Executes, Saga, saga_spec};

use super::{DefinitionProblem, ModelDef, Over, Resources, World, Written};
use crate::DefinitionError;
use std::rc::Rc;

/// A model, built and checked. Cheap to clone. See [the module's
/// example](crate::model#examples).
#[derive(Clone)]
pub struct Model(pub(crate) Rc<ModelDef>);

impl std::fmt::Debug for Model {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Model").finish_non_exhaustive()
    }
}

impl Model {
    /// Start declaring a model.
    pub fn builder(name: impl Into<Name>) -> ModelBuilder {
        ModelBuilder::new(name)
    }
    /// The name it was declared with in [`Model::builder`].
    #[must_use]
    pub fn name(&self) -> &str {
        &self.0.name
    }
}

/// A model being declared. `build` checks the declaration.
/// See [the module's example](crate::model#examples).
#[must_use = "a model is declared for nothing until it is built: end it with .build()"]
#[derive(Debug)]
pub struct ModelBuilder {
    spec: ModelSpec,
}

impl ModelBuilder {
    pub(super) fn new(name: impl Into<Name>) -> ModelBuilder {
        ModelBuilder { spec: ModelSpec::new(name) }
    }

    /// An aggregate of the model: `.aggregate(Account)`.
    pub fn aggregate<A: Aggregate>(self, _: A) -> Self {
        self.lower(|spec| spec.aggregate(aggregate_spec::<A>()))
    }

    /// A view over the sources it lists: aggregates' events, or other views'
    /// emitted events. Anyone reads it, or a view that guards its reads (its
    /// `Context` or its `Rejection` is not `()` or `Infallible`) judges its
    /// own reads, or comes with the validator each run builds afresh over
    /// that run's [`Resources`] ([`View::validated_by`](crate::View::validated_by)), which judges each
    /// client's read through a [`Host`](crate::host::Host).
    ///
    /// ```
    /// # use alchemy_domain_test::prelude::*;
    /// # use bank_domain::*;
    /// Model::builder("Bank").aggregate(Account).view(LargeMovements);
    /// Model::builder("Bank").aggregate(Account).view(AccountSummary); // it judges its own reads
    /// ```
    ///
    /// A view that guards its reads and judges none of them does not compile:
    ///
    /// ```compile_fail,E0277
    /// # use alchemy_domain_test::prelude::*;
    /// # use bank_domain::{Account, CurrentActor, NotOwner};
    /// #[derive(Debug, View)]
    /// #[view(sources(Account), context = CurrentActor, rejection = NotOwner)]
    /// struct Balances;
    ///
    /// impl Folds<Account> for Balances {}
    ///
    /// Model::builder("Bank").aggregate(Account).view(Balances);
    /// ```
    pub fn view(self, view: impl ViewRegistration) -> Self {
        self.lower(|spec| spec.view(view.lower()))
    }

    /// A policy over the sources it lists, which each run of the model (each
    /// order a story explores, each sequence `Verify` runs) builds afresh
    /// with `make`, over that run's [`Resources`]: no run sees what
    /// another's policy holds. `.policy(|_| Forward)`,
    /// `.policy(|r| Deadlines { held: r.shared() })`.
    pub fn policy<P: Policy>(self, make: impl Fn(&mut Resources) -> P + 'static) -> Self {
        self.lower(|spec| spec.policy(policy_spec(make)))
    }

    /// A projection over the sources it lists, which each run builds afresh
    /// with `make`, with the store it owns, over that run's [`Resources`]:
    /// `.projection(|r| Ledger { store: r.shared() })`. It is handed one
    /// input at a time. One that fails is built afresh with `make` before it
    /// is handed anything else: the store it takes from the run's
    /// [`Resources`] is the same, what it held itself is gone.
    pub fn projection<P: Projection>(self, make: impl Fn(&mut Resources) -> P + 'static) -> Self {
        self.projection_in_batches(1, make)
    }

    /// A projection, as [`projection`](Self::projection), handed up to
    /// `size` of a key's inputs at once (upstream's `batch: { size }`), and
    /// one that [`Batches`](crate::projection::Batches) told each time a run
    /// of them ends: `.projection_in_batches(10, |r| Ledger { store: r.shared() })`.
    /// A batch is handed over once it is full, and before anything reads the
    /// model or the story's step ends; a [`Host`](crate::host::Host) never
    /// holds one past what set it off. A size of 0 is refused as the model
    /// is built.
    pub fn projection_in_batches<P: Projection>(
        self,
        size: usize,
        make: impl Fn(&mut Resources) -> P + 'static,
    ) -> Self {
        let (projection, problems) = projection_spec(size, make);
        self.refusing(problems).lower(|spec| spec.projection(projection))
    }

    /// A stream of the model, which one of its projections writes. Anyone
    /// reads it, or a stream that guards its reads judges its own reads,
    /// `.stream(AccountCard)`, or comes with its validator
    /// ([`Stream::validated_by`](crate::stream::Stream::validated_by)). One that judges none of them does not compile:
    ///
    /// ```compile_fail,E0277
    /// # use alchemy_domain_test::prelude::*;
    /// # use alchemy_domain_test::stream::Stream;
    /// # use bank_domain::{Account, CardEvent, CurrentActor, NotOwner};
    /// #[derive(Debug, Stream)]
    /// #[stream(event = CardEvent, context = CurrentActor, rejection = NotOwner)]
    /// struct Cards;
    ///
    /// Model::builder("Bank").aggregate(Account).stream(Cards);
    /// ```
    pub fn stream(self, stream: impl StreamRegistration) -> Self {
        self.lower(|spec| spec.stream(stream.lower()))
    }

    /// Host a decision: the commands it decides reach it, and it records on
    /// the model's aggregates.
    pub fn decision<D: Decision>(self, _: D) -> Self {
        self.lower(|spec| spec.decision(decision_spec::<D>()))
    }

    /// A rewrite that may run on the model's aggregates: a story's `rewrite`
    /// step and [`Effects::rewrite`](crate::Effects::rewrite) run only rewrites the model lists.
    /// Named by its type, `.rewrite::<ForgetOwner>()`: a rewrite's value is
    /// its input, which a model is not given.
    pub fn rewrite<R: Rewrite>(self) -> Self {
        self.lower(|spec| spec.rewrite(rewrite_spec::<R>()))
    }

    /// The compaction `C` of one of the model's aggregates, implemented by
    /// what each run builds afresh with `make`, with where it keeps the
    /// events it replaces, over that run's [`Resources`]:
    /// `.compaction(BringForward, |r| Archived { store: r.shared() })`.
    pub fn compaction<C: Compaction, H: Compacts<C>>(
        self,
        _: C,
        make: impl Fn(&mut Resources) -> H + 'static,
    ) -> Self {
        let compaction = compaction_spec::<C, H>(make);
        self.lower(|spec| spec.compaction(compaction))
    }

    /// The query `Q`, answered by the handler each run builds afresh with
    /// `make`, with the store it reads, over that run's [`Resources`]:
    /// `.query(AccountTotal, |r| LedgerTotals { store: r.shared() })`. The
    /// handler is any type that [`Answers`] it, of this crate or another.
    /// A paged query is registered with [`paged_query`](Self::paged_query):
    ///
    /// ```compile_fail,E0277
    /// # use alchemy_domain_test::prelude::*;
    /// # use bank_domain::{AccountMovements, LedgerMovements};
    /// Model::builder("Bank").query(AccountMovements, |r| LedgerMovements { store: r.shared() });
    /// ```
    pub fn query<Q: UnpagedQuery, H: Answers<Q>>(
        self,
        _: Q,
        make: impl Fn(&mut Resources) -> H + 'static,
    ) -> Self {
        let query = query_spec::<Q, H>(make);
        self.lower(|spec| spec.query(query))
    }

    /// The paged query `Q`, answered a page at a time by the handler each
    /// run builds afresh with `make`, at the page sizes its type declares
    /// ([`DEFAULT_TAKE`](AnswersPages::DEFAULT_TAKE), [`MAX_TAKE`](AnswersPages::MAX_TAKE)).
    pub fn paged_query<Q: PagedQuery, H: AnswersPages<Q>>(
        self,
        _: Q,
        make: impl Fn(&mut Resources) -> H + 'static,
    ) -> Self {
        let query = paged_query_spec::<Q, H>(make);
        self.lower(|spec| spec.query(query))
    }

    /// The saga `S`, its runs run by what each run of the model builds
    /// afresh with `make`, over that run's [`Resources`]:
    /// `.saga(Transfer, |_| Transfers)`.
    pub fn saga<S: Saga, H: Executes<S>>(
        self,
        _: S,
        make: impl Fn(&mut Resources) -> H + 'static,
    ) -> Self {
        let saga = saga_spec::<S, H>(make);
        self.lower(|spec| spec.saga(saga))
    }

    /// A rule that holds whenever nothing is left to react, written with
    /// [`rule!`](crate::rule): `.invariant("NoNegativeCount", rule!(|world| ..))`.
    pub fn invariant(self, name: impl Into<Name>, holds: Written<fn(&World<'_>) -> bool>) -> Self {
        self.lower(|spec| spec.invariant(name.into(), holds))
    }

    /// A relation: a rule about a few instances, one of each aggregate it
    /// names, that holds of every choice of them, no two the same,
    /// whenever nothing is left to react (upstream's `Domain.Relation`):
    /// `.relation("AMemberIsInTheirSeat", (Member, Seat), rule!(|(member, seat)| ..))`.
    /// An aggregate named twice, `(Account, Account)`, is two instances of
    /// it. The model has to have each aggregate.
    pub fn relation<O: Over>(
        self,
        name: impl Into<Name>,
        _: O,
        holds: Written<for<'a> fn(O::Instances<'a>) -> bool>,
    ) -> Self {
        let holds =
            holds.map(|holds| move |chosen: &[Related<'_>]| O::instances(chosen).is_none_or(holds));
        self.lower(|spec| spec.relation_over(name.into(), O::aggregates(), holds))
    }

    /// A rule that holds once every reaction and scheduled command has run.
    pub fn eventually(self, name: impl Into<Name>, holds: Written<fn(&World<'_>) -> bool>) -> Self {
        self.lower(|spec| spec.eventually(name.into(), holds))
    }

    /// What some sequence of commands must reach: a model that refuses everything fails it.
    pub fn sometimes(self, name: impl Into<Name>, holds: Written<fn(&World<'_>) -> bool>) -> Self {
        self.lower(|spec| spec.sometimes(name.into(), holds))
    }

    /// Check the declaration.
    ///
    /// # Errors
    /// Every problem found in the declaration.
    pub fn build(self) -> Result<Model, DefinitionError> {
        self.spec.build()
    }

    fn lower(self, declare: impl FnOnce(ModelSpec) -> ModelSpec) -> Self {
        ModelBuilder { spec: declare(self.spec) }
    }

    fn refusing(self, problems: Vec<DefinitionProblem>) -> Self {
        problems
            .into_iter()
            .fold(self, |builder, problem| builder.lower(|spec| spec.refuse(problem)))
    }
}
