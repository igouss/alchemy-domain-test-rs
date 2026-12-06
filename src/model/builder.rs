//! Declaring a model: each typed block is lowered into its spec as it is
//! declared.

use crate::aggregate::Aggregate;
use crate::aggregate::lower::aggregate_spec;
use crate::decision::{Decision, decision_spec};
use crate::dynamic::ModelSpec;
use crate::message::Exit;
use crate::policy::Policy;
use crate::policy::lower::policy_spec;
use crate::projection::lower::projection_spec;
use crate::projection::{Projection, Stream, stream_spec};
use crate::query::{
    Answers, AnswersPages, Ask, Page, PageRequest, PagedQuery, Query, Take, paged_query_by_spec,
    paged_query_spec, query_by_spec, query_spec,
};
use crate::rewrite::{Compaction, Rewrite, compaction_spec, rewrite_spec};
use crate::saga::{Saga, saga_spec};
use crate::view::View;
use crate::view::lower::view_spec;

use super::{DefinitionError, DefinitionProblem, Model, Over, Resources, World};

/// A model being declared. `build` checks the declaration.
#[must_use = "a model is declared for nothing until it is built: end it with .build()"]
pub struct ModelBuilder {
    /// The declaration so far, each typed block lowered into its spec.
    spec: ModelSpec,
}

impl ModelBuilder {
    /// A model named `name` with nothing declared yet.
    pub(super) fn new(name: impl Into<String>) -> ModelBuilder {
        ModelBuilder {
            spec: ModelSpec::new(name),
        }
    }

    /// An aggregate of the model.
    pub fn aggregate<A: Aggregate>(self) -> Self {
        self.lower(|spec| spec.aggregate(aggregate_spec::<A>()))
    }

    /// A view over the sources it lists: aggregates' events, or other views'
    /// emitted events.
    pub fn view<V: View>(self) -> Self {
        let (view, problems) = view_spec::<V>();
        self.refusing(problems).lower(|spec| spec.view(view))
    }

    /// A policy over the sources it lists, which each run of the model (each
    /// order a story explores, each sequence `Verify` runs) builds afresh as
    /// `P::default()`: no run sees what another's policy holds.
    pub fn policy<P: Policy + Default>(self) -> Self {
        self.policy_with(|_| P::default())
    }

    /// A policy each run builds afresh with `make`, over that run's
    /// [`Resources`]: `policy_with(|r| Deadlines { held: r.shared() })`.
    pub fn policy_with<P: Policy>(self, make: impl Fn(&mut Resources) -> P + 'static) -> Self {
        let (policy, problems) = policy_spec(make);
        self.refusing(problems).lower(|spec| spec.policy(policy))
    }

    /// A projection over the sources it lists, which each run of the model
    /// builds afresh as `P::default()`.
    pub fn projection<P: Projection + Default>(self) -> Self {
        self.projection_with(|_| P::default())
    }

    /// A projection each run builds afresh with `make`, with the store it
    /// owns, over that run's [`Resources`]:
    /// `projection_with(|r| Ledger { store: r.shared() })`.
    pub fn projection_with<P: Projection>(
        self,
        make: impl Fn(&mut Resources) -> P + 'static,
    ) -> Self {
        let (projection, problems) = projection_spec(make);
        self.refusing(problems)
            .lower(|spec| spec.projection(projection))
    }

    /// A stream of the model, which one of its projections writes.
    pub fn stream<St: Stream>(self) -> Self {
        self.lower(|spec| spec.stream(stream_spec::<St>()))
    }

    /// Host a decision: the commands it decides reach it, and it records on
    /// the model's aggregates.
    pub fn decision<D: Decision>(self) -> Self {
        self.lower(|spec| spec.decision(decision_spec::<D>()))
    }

    /// A rewrite that may run on the model's aggregates: a story's `rewrite`
    /// step and [`Effects::rewrite`](crate::effects::Effects::rewrite) run only rewrites the model lists.
    pub fn rewrite<R: Rewrite>(self) -> Self {
        self.lower(|spec| spec.rewrite(rewrite_spec::<R>()))
    }

    /// A compaction of one of the model's aggregates, which each run of the
    /// model builds afresh as `C::default()`.
    pub fn compaction<C: Compaction + Default>(self) -> Self {
        self.compaction_with(|_| C::default())
    }

    /// A compaction each run builds afresh with `make`, with where it keeps
    /// the events it replaces, over that run's [`Resources`].
    pub fn compaction_with<C: Compaction>(
        self,
        make: impl Fn(&mut Resources) -> C + 'static,
    ) -> Self {
        let compaction = compaction_spec(make);
        self.lower(|spec| spec.compaction(compaction))
    }

    /// A query that answers one result, which each run of the model builds
    /// afresh as `Q::default()`.
    pub fn query<Q: Answers + Default>(self) -> Self {
        self.query_with(|_| Q::default())
    }

    /// A query that answers one result, which each run builds afresh with
    /// `make`, with the store it reads, over that run's [`Resources`]:
    /// `query_with(|r| AccountTotal { store: r.shared() })`.
    pub fn query_with<Q: Answers>(self, make: impl Fn(&mut Resources) -> Q + 'static) -> Self {
        let query = query_spec(make);
        self.lower(|spec| spec.query(query))
    }

    /// A paged query, which each run of the model builds afresh as
    /// `Q::default()`.
    pub fn paged_query<Q: AnswersPages + Default>(self) -> Self {
        self.paged_query_with(|_| Q::default())
    }

    /// A paged query each run builds afresh with `make`, with the store it
    /// reads, over that run's [`Resources`]: a run's page sizes are
    /// [`take`](AnswersPages::take) of the value it built.
    pub fn paged_query_with<Q: AnswersPages>(
        self,
        make: impl Fn(&mut Resources) -> Q + 'static,
    ) -> Self {
        let query = paged_query_spec(make);
        self.lower(|spec| spec.query(query))
    }

    /// A query declared in another crate, answered by `answer`: a query of a
    /// contract the model shares with another implementation of the system
    /// (a service that is not event-sourced, behind a
    /// [`Driver`](crate::driver::Driver)), which the model's crate cannot
    /// implement [`Answers`] for. Its handler is `answer`, in every run: it
    /// reads what [`Ask`] gives (the model as it stands, who asks, the time)
    /// and keeps nothing of its own between asks.
    pub fn query_by<Q: Query>(
        self,
        answer: impl Fn(&Q::Input, &Ask<'_>) -> Exit<Q::Output, Q::Rejection> + 'static,
    ) -> Self {
        let query = query_by_spec::<Q>(answer);
        self.lower(|spec| spec.query(query))
    }

    /// A paged query declared in another crate, answered a page at a time by
    /// `answer` with these page sizes: see [`query_by`](Self::query_by). The
    /// handler is given the page asked for, its `take` clamped to them.
    pub fn paged_query_by<Q: PagedQuery>(
        self,
        take: Take,
        answer: impl Fn(&Q::Input, &PageRequest, &Ask<'_>) -> Exit<Page<Q::Row>, Q::Rejection> + 'static,
    ) -> Self {
        let query = paged_query_by_spec::<Q>(take, answer);
        self.lower(|spec| spec.query(query))
    }

    /// A saga, which each run of the model builds afresh as `S::default()`.
    pub fn saga<S: Saga + Default>(self) -> Self {
        self.saga_with(|_| S::default())
    }

    /// A saga each run builds afresh with `make`, over that run's [`Resources`].
    pub fn saga_with<S: Saga>(self, make: impl Fn(&mut Resources) -> S + 'static) -> Self {
        let saga = saga_spec(make);
        self.lower(|spec| spec.saga(saga))
    }

    /// A rule that holds whenever nothing is left to react.
    pub fn invariant(self, name: &str, holds: impl Fn(&World<'_>) -> bool + 'static) -> Self {
        self.lower(|spec| spec.invariant(name, holds))
    }

    /// A relation: a rule about a few instances, one of each aggregate it is
    /// [`Over`], that holds of every choice of them, no two the same,
    /// whenever nothing is left to react (upstream's `Domain.Relation`):
    /// `relation::<(Member, Seat)>("AMemberIsInTheirSeat", |(member, seat)| ..)`.
    /// An aggregate named twice, `(Account, Account)`, is two instances of
    /// it. The model has to have each aggregate.
    pub fn relation<O: Over>(
        self,
        name: &str,
        holds: impl for<'a> Fn(O::Instances<'a>) -> bool + 'static,
    ) -> Self {
        self.lower(|spec| {
            spec.relation_over(name, O::aggregates(), move |chosen| {
                O::instances(chosen).is_none_or(&holds)
            })
        })
    }

    /// A rule that holds once every reaction and scheduled command has run.
    pub fn eventually(self, name: &str, holds: impl Fn(&World<'_>) -> bool + 'static) -> Self {
        self.lower(|spec| spec.eventually(name, holds))
    }

    /// What some sequence of commands must reach: a model that refuses everything fails it.
    pub fn sometimes(self, name: &str, holds: impl Fn(&World<'_>) -> bool + 'static) -> Self {
        self.lower(|spec| spec.sometimes(name, holds))
    }

    /// Check the declaration: every problem in it, or the model.
    ///
    /// # Errors
    /// Every problem found in the declaration.
    pub fn build(self) -> Result<Model, DefinitionError> {
        self.spec.build()
    }

    /// The spec with one more block, lowered from a typed declaration.
    fn lower(self, declare: impl FnOnce(ModelSpec) -> ModelSpec) -> Self {
        ModelBuilder {
            spec: declare(self.spec),
        }
    }

    /// The spec with the problems a typed declaration found itself.
    fn refusing(self, problems: Vec<DefinitionProblem>) -> Self {
        problems.into_iter().fold(self, |builder, problem| {
            builder.lower(|spec| spec.refuse(problem))
        })
    }
}
