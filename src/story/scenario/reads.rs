//! A story's steps that read what the model holds: `state`, `view`,
//! `emitted`, `streamed`, `query` and `resource`.

use crate::aggregate::{Aggregate, Ref};
use crate::dynamic::{Key, Name, Val};
use crate::message::Matches;
use crate::projection::{Stream, stream_spec};
use crate::query::{AnswersPages, Page, PageOptions, Query};
use crate::runtime::EmissionVal;
use crate::story::{Check, Checking, Named, QueryExpect, Shown, StreamId, answered, rows_of};
use crate::view::lower::emission;
use crate::view::{Emission, View};
use std::marker::PhantomData;
use std::rc::Rc;

use super::Scenario;

/// The type of a [`Scenario`] (or a [`Spec`](crate::spec::Spec)) whose last
/// step asked a query `Q`: `rejected` takes only what that query refuses with.
pub struct Asked<Q>(PhantomData<Q>);

impl<Q: Query> Scenario<Asked<Q>> {
    /// The query refused the caller with exactly this rejection.
    pub fn rejected(self, rejection: Q::Rejection) -> Self {
        self.then_do(|steps| steps.rejected(Val::new(rejection)))
    }
}

impl<Last> Scenario<Last> {
    /// An aggregate instance's state matches `expected`: equals it, or
    /// matches it as a pattern does (see [`Matches`]).
    pub fn state<A: Aggregate>(self, instance: &Ref<A>, expected: impl Matches<A::State>) -> Self {
        self.then_do(|steps| steps.state_on(StreamId::of(instance), matching(expected)))
    }

    /// An aggregate instance's state passes `holds`: check the fields that matter.
    pub fn state_is<A: Aggregate>(
        self,
        instance: &Ref<A>,
        holds: impl Fn(&A::State) -> bool + 'static,
    ) -> Self {
        self.then_do(|steps| steps.state_on(StreamId::of(instance), holds_for(holds)))
    }

    /// A view key's state matches `expected`: equals it, or matches it as a
    /// pattern does (see [`Matches`]).
    pub fn view<V: View>(self, key: &str, expected: impl Matches<V::State>) -> Self {
        self.then_do(|steps| steps.view_on(Named::view::<V>(), key, Some(matching(expected))))
    }

    /// A view key's state passes `holds`.
    pub fn view_is<V: View>(self, key: &str, holds: impl Fn(&V::State) -> bool + 'static) -> Self {
        self.then_do(|steps| steps.view_on(Named::view::<V>(), key, Some(holds_for(holds))))
    }

    /// The value of type `T` the run's handlers share (the store a
    /// projection writes, taken with [`Resources::shared`](crate::model::Resources::shared))
    /// passes `holds`.
    /// Each run has its own: the step reads the one of the order it runs in.
    pub fn resource<T: 'static>(self, holds: impl Fn(&T) -> bool + 'static) -> Self {
        self.then_do(|steps| steps.resource(holds))
    }

    /// No event has reached this view key.
    pub fn view_none<V: View>(self, key: &str) -> Self {
        self.then_do(|steps| steps.view_on(Named::view::<V>(), key, None))
    }

    /// Every event a view key has emitted, in order: each matches the
    /// expected one at its place (equals it, or matches it as a pattern does).
    pub fn emitted<V, I>(self, key: &str, expected: I) -> Self
    where
        V: View,
        I: IntoIterator,
        I::Item: Matches<V::Event>,
    {
        let expected = expected.into_iter().map(matching).collect();
        self.then_do(|steps| steps.emitted_on(Named::view::<V>(), key, expected))
    }

    /// The view key has emitted nothing.
    pub fn emitted_nothing<V: View>(self, key: &str) -> Self {
        self.emitted::<V, [V::Event; 0]>(key, [])
    }

    /// Every event a view key has emitted, each with the key's state after it, passes `holds`.
    pub fn emitted_is<V: View>(
        self,
        key: &str,
        holds: impl Fn(&[Emission<V>]) -> bool + 'static,
    ) -> Self {
        self.then_do(|steps| {
            steps.emitted_is_on(Named::view::<V>(), key, move |log| {
                holds(&emissions::<V>(log))
            })
        })
    }

    /// The next entries appended to a stream key, since the last `streamed`
    /// step on it: each matches the expected one at its place (equals it, or
    /// matches it as a pattern does). Entries after them are still new.
    pub fn streamed<St, I>(self, key: &str, expected: I) -> Self
    where
        St: Stream,
        I: IntoIterator,
        I::Item: Matches<St::Event>,
    {
        let expected = expected.into_iter().map(matching).collect();
        self.then_do(|steps| steps.streamed_on(stream_spec::<St>(), key, expected))
    }

    /// Nothing new was appended to a stream key since the last `streamed` step on it.
    pub fn streamed_nothing<St: Stream>(self, key: &str) -> Self {
        self.streamed::<St, [St::Event; 0]>(key, [])
    }

    fn ask<Q: Query>(
        self,
        input: Q::Input,
        page: PageOptions,
        shown: Option<Shown>,
        expect: QueryExpect,
    ) -> Scenario<Asked<Q>> {
        self.then_do(|steps| {
            steps.ask(
                Name::of_static(Q::NAME),
                Key::of::<Q>(),
                Val::new(input),
                page,
                shown,
                expect,
            )
        })
    }

    /// Ask a query (as the services provided so far, who is asking among them),
    /// and its answer matches `expected`: a value, or a pattern. A paged
    /// query answers its first page, at its default size (as upstream's
    /// `Story.query` without page options).
    pub fn query<Q: Query>(
        self,
        input: Q::Input,
        expected: impl Matches<Q::Output>,
    ) -> Scenario<Asked<Q>> {
        let (shown, expect) = answered(matching(expected));
        self.ask::<Q>(input, PageOptions::new(), shown, expect)
    }

    /// Ask a query, and its answer passes `check`: `Err` says why not. A
    /// paged query answers its first page, at its default size.
    pub fn query_is<Q: Query>(
        self,
        input: Q::Input,
        check: impl Fn(&Q::Output) -> Result<(), String> + 'static,
    ) -> Scenario<Asked<Q>> {
        self.ask::<Q>(input, PageOptions::new(), None, holds::<Q::Output>(check))
    }

    /// Ask a query, and it refuses the caller: assert with what in a
    /// `rejected` step next, or the story fails.
    pub fn query_rejected<Q: Query>(self, input: Q::Input) -> Scenario<Asked<Q>> {
        self.ask::<Q>(input, PageOptions::new(), None, QueryExpect::Rejection)
    }

    /// Like [`query`](Self::query), asking a paged query for one page.
    pub fn query_page<Q: AnswersPages>(
        self,
        input: Q::Input,
        page: PageOptions,
        expected: impl Matches<Page<Q::Row>>,
    ) -> Scenario<Asked<Q>> {
        let (shown, expect) = answered(matching(expected));
        self.ask::<Q>(input, page, shown, expect)
    }

    /// Ask a paged query for a page: its rows are these, each a value or a
    /// pattern, in order, and no more.
    pub fn query_rows<Q: AnswersPages>(
        self,
        input: Q::Input,
        page: PageOptions,
        rows: impl IntoIterator<Item = impl Matches<Q::Row>>,
    ) -> Scenario<Asked<Q>> {
        let (shown, expect) = rows_of(
            |answer: &Val| {
                answer
                    .downcast_ref::<Page<Q::Row>>()
                    .map(|page| page.entries.iter().cloned().map(Val::new).collect())
            },
            rows.into_iter().map(matching).collect(),
        );
        self.ask::<Q>(input, page, Some(shown), expect)
    }

    /// Like [`query_is`](Self::query_is), asking a paged query for one page.
    pub fn query_page_is<Q: AnswersPages>(
        self,
        input: Q::Input,
        page: PageOptions,
        check: impl Fn(&Page<Q::Row>) -> Result<(), String> + 'static,
    ) -> Scenario<Asked<Q>> {
        self.ask::<Q>(input, page, None, holds::<Page<Q::Row>>(check))
    }

    /// Like [`query_rejected`](Self::query_rejected), asking a paged query
    /// for one page.
    pub fn query_page_rejected<Q: AnswersPages>(
        self,
        input: Q::Input,
        page: PageOptions,
    ) -> Scenario<Asked<Q>> {
        self.ask::<Q>(input, page, None, QueryExpect::Rejection)
    }
}

/// A view key's emitted events, from the runtime's log of it.
fn emissions<V: View>(log: &[EmissionVal]) -> Vec<Emission<V>> {
    log.iter().filter_map(emission::<V>).collect()
}

/// What a step expects of a `T`, lowered: a value or a pattern, which the
/// report shows.
pub(crate) fn matching<T: 'static>(expected: impl Matches<T>) -> Check {
    let expected = Rc::new(expected);
    Check(Checking::Matches {
        expected: expected.clone(),
        matches: Rc::new(move |actual: &Val| {
            actual
                .downcast_ref::<T>()
                .is_some_and(|actual| expected.matches(actual))
        }),
    })
}

/// What a `query_is` step expects of an answer, a `T`: `check` passes.
pub(crate) fn holds<T: 'static>(check: impl Fn(&T) -> Result<(), String> + 'static) -> QueryExpect {
    QueryExpect::Answer(Rc::new(move |_, actual, label, fail| {
        let actual = actual
            .downcast_ref::<T>()
            .ok_or_else(|| fail(format!("{label} answered another type")))?;
        check(actual).map_err(fail)
    }))
}

/// A check a `T` passes, lowered.
fn holds_for<T: 'static>(holds: impl Fn(&T) -> bool + 'static) -> Check {
    Check(Checking::Holds(Rc::new(move |state: &Val| {
        state.downcast_ref::<T>().is_some_and(&holds)
    })))
}
