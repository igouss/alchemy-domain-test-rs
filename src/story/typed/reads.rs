//! A story's steps that read what the system holds: `state`, `view`,
//! `emitted`, `streamed` and `resource` inside the model, the queries a
//! client asks, and a client's `read` of a view and `peek` at a stream,
//! which their validators judge.

use crate::Aggregate;
use crate::Story;
use crate::View;
use crate::aggregate::Ref;
use crate::context::CarriesFor;
use crate::dynamic::{Key, Val};
use crate::message::Matches;
use crate::message::short_type_name;
use crate::query::{Page, PageOptions, PagedQuery, Query};
use crate::runtime::EmissionVal;
use crate::story::{
    Check, Checking, ClientRead, Expecting, Pattern, QueryExpect, QueryStep, ReadExpect, Shown,
    StreamId, WhiteBox, answered, rows_of,
};
use crate::stream::{Stream, stream_spec};
use crate::view::Emission;
use crate::view::emission;
use std::marker::PhantomData;
use std::rc::Rc;

/// The type of a [`Story`] whose last step asked a query `Q` that it
/// expects to refuse the caller: `rejected` takes only what that query
/// refuses with.
#[derive(Debug)]
pub struct Asked<Q>(PhantomData<Q>);

impl<Q: Query, R, X> Story<R, Asked<Q>, X> {
    /// The query refused the caller with exactly this rejection.
    pub fn rejected(self, rejection: Q::Rejection) -> Story<R, (), X> {
        self.then_do(|steps| steps.rejected(Val::new(rejection)))
    }
}

/// The type of a [`Story`] whose last step read a view `V` that it expects
/// to refuse the reader: `rejected` takes only what `V` refuses with.
#[derive(Debug)]
pub struct Read<V>(PhantomData<V>);

impl<V: View, R, X> Story<R, Read<V>, X> {
    /// The view's validator refused the reader with exactly this rejection.
    pub fn rejected(self, rejection: V::Rejection) -> Story<R, (), X> {
        self.then_do(|steps| steps.rejected(Val::new(rejection)))
    }
}

/// The type of a [`Story`] whose last step peeked at a stream `St` that it
/// expects to refuse the reader: `rejected` takes only what `St` refuses with.
#[derive(Debug)]
pub struct Peeked<St>(PhantomData<St>);

impl<St: Stream, R, X> Story<R, Peeked<St>, X> {
    /// The stream's validator refused the reader with exactly this rejection.
    pub fn rejected(self, rejection: St::Rejection) -> Story<R, (), X> {
        self.then_do(|steps| steps.rejected(Val::new(rejection)))
    }
}

impl<R, L, X> Story<R, L, X> {
    /// Read a view key as a client does (upstream's `get` through an Api),
    /// with the services provided so far, who reads among them: the view's
    /// validator lets the reader through, and the key's state matches
    /// `expected`. Only the model in memory serves a view's reads.
    pub fn read<V: View>(
        self,
        _: V,
        key: &str,
        expected: impl Matches<V::State>,
    ) -> Story<WhiteBox, (), X>
    where
        X: CarriesFor<V::Context, V>,
    {
        let read = ClientRead::View(Key::of::<V>(V::NAME));
        let carried = Some(self.carried.read_by::<V::Context, V>());
        self.then_do(|steps| {
            steps.reading(read, key, ReadExpect::Reads(matching(expected)), carried)
        })
    }

    /// Read a view key as a client does: its validator lets the reader
    /// through, and no event has reached the key (upstream's read answers `null`).
    pub fn read_none<V: View>(self, _: V, key: &str) -> Story<WhiteBox, (), X>
    where
        X: CarriesFor<V::Context, V>,
    {
        let read = ClientRead::View(Key::of::<V>(V::NAME));
        let carried = Some(self.carried.read_by::<V::Context, V>());
        self.then_do(|steps| steps.reading(read, key, ReadExpect::Nothing, carried))
    }

    /// Read a view key as a client does, and its validator refuses the
    /// reader: assert with what in a `rejected` step next, or the story fails.
    pub fn read_rejected<V: View>(self, _: V, key: &str) -> Story<WhiteBox, Read<V>, X>
    where
        X: CarriesFor<V::Context, V>,
    {
        let read = ClientRead::View(Key::of::<V>(V::NAME));
        let carried = Some(self.carried.read_by::<V::Context, V>());
        self.then_do(|steps| steps.reading(read, key, ReadExpect::Rejection, carried))
    }

    /// Read a stream key's latest entry as a client does (upstream's
    /// `peek`): the stream's validator lets the reader through, and the
    /// entry's event matches `expected`.
    pub fn peek<St: Stream>(
        self,
        _: St,
        key: &str,
        expected: impl Matches<St::Event>,
    ) -> Story<WhiteBox, (), X>
    where
        X: CarriesFor<St::Context, St>,
    {
        let read = ClientRead::Latest(Key::of::<St>(St::NAME));
        let carried = Some(self.carried.read_by::<St::Context, St>());
        self.then_do(|steps| {
            steps.reading(read, key, ReadExpect::Reads(matching(expected)), carried)
        })
    }

    /// Read a stream key's latest entry as a client does: its validator lets
    /// the reader through, and the key has no entry.
    pub fn peek_none<St: Stream>(self, _: St, key: &str) -> Story<WhiteBox, (), X>
    where
        X: CarriesFor<St::Context, St>,
    {
        let read = ClientRead::Latest(Key::of::<St>(St::NAME));
        let carried = Some(self.carried.read_by::<St::Context, St>());
        self.then_do(|steps| steps.reading(read, key, ReadExpect::Nothing, carried))
    }

    /// Read a stream key's latest entry as a client does, and its validator
    /// refuses the reader: assert with what in a `rejected` step next.
    pub fn peek_rejected<St: Stream>(self, _: St, key: &str) -> Story<WhiteBox, Peeked<St>, X>
    where
        X: CarriesFor<St::Context, St>,
    {
        let read = ClientRead::Latest(Key::of::<St>(St::NAME));
        let carried = Some(self.carried.read_by::<St::Context, St>());
        self.then_do(|steps| steps.reading(read, key, ReadExpect::Rejection, carried))
    }

    /// An aggregate instance's state matches `expected`: equals it, or
    /// matches it as a pattern does (see [`Matches`]).
    pub fn state<A: Aggregate>(
        self,
        instance: &Ref<A>,
        expected: impl Matches<A::State>,
    ) -> Story<WhiteBox, L, X> {
        self.then_do(|steps| steps.state_on(StreamId::of(instance), matching(expected)))
    }

    /// An aggregate instance's state passes `holds`: check the fields that matter.
    pub fn state_is<A: Aggregate>(
        self,
        instance: &Ref<A>,
        holds: impl Fn(&A::State) -> bool + 'static,
    ) -> Story<WhiteBox, L, X> {
        self.then_do(|steps| steps.state_on(StreamId::of(instance), holds_for(holds)))
    }

    /// A view key's state matches `expected`: equals it, or matches it as a
    /// pattern does (see [`Matches`]).
    pub fn view<V: View>(
        self,
        _: V,
        key: &str,
        expected: impl Matches<V::State>,
    ) -> Story<WhiteBox, L, X> {
        self.then_do(|steps| steps.view_on(Key::of::<V>(V::NAME), key, Some(matching(expected))))
    }

    /// A view key's state passes `holds`.
    pub fn view_is<V: View>(
        self,
        _: V,
        key: &str,
        holds: impl Fn(&V::State) -> bool + 'static,
    ) -> Story<WhiteBox, L, X> {
        self.then_do(|steps| steps.view_on(Key::of::<V>(V::NAME), key, Some(holds_for(holds))))
    }

    /// The value of type `T` the run's handlers share (the store a
    /// projection writes, taken with [`Resources::shared`](crate::model::Resources::shared))
    /// passes `holds`.
    /// Each run has its own: the step reads the one of the order it runs in.
    pub fn resource<T: 'static>(
        self,
        holds: impl Fn(&T) -> bool + 'static,
    ) -> Story<WhiteBox, L, X> {
        self.then_do(|steps| steps.resource(holds))
    }

    /// No event has reached this view key.
    pub fn view_none<V: View>(self, _: V, key: &str) -> Story<WhiteBox, L, X> {
        self.then_do(|steps| steps.view_on(Key::of::<V>(V::NAME), key, None))
    }

    /// Every event a view key has emitted, in order: each matches the
    /// expected one at its place (equals it, or matches it as a pattern does).
    pub fn emitted<V, I>(self, _: V, key: &str, expected: I) -> Story<WhiteBox, L, X>
    where
        V: View,
        I: IntoIterator,
        I::Item: Matches<V::Event>,
    {
        let expected = expected.into_iter().map(matching).collect();
        self.then_do(|steps| steps.emitted_on(Key::of::<V>(V::NAME), key, expected))
    }

    /// The view key has emitted nothing.
    pub fn emitted_nothing<V: View>(self, view: V, key: &str) -> Story<WhiteBox, L, X> {
        self.emitted(view, key, [] as [V::Event; 0])
    }

    /// Every event a view key has emitted, each with the key's state after it, passes `holds`.
    pub fn emitted_is<V: View>(
        self,
        _: V,
        key: &str,
        holds: impl Fn(&[Emission<V>]) -> bool + 'static,
    ) -> Story<WhiteBox, L, X> {
        self.then_do(|steps| {
            steps.emitted_is_on(Key::of::<V>(V::NAME), key, move |log| holds(&emissions::<V>(log)))
        })
    }

    /// The next entries appended to a stream key, since the last `streamed`
    /// step on it: each matches the expected one at its place (equals it, or
    /// matches it as a pattern does). Entries after them are still new.
    pub fn streamed<St, I>(self, _: St, key: &str, expected: I) -> Story<WhiteBox, L, X>
    where
        St: Stream,
        I: IntoIterator,
        I::Item: Matches<St::Event>,
    {
        let expected = expected.into_iter().map(matching).collect();
        self.then_do(|steps| steps.streamed_on(stream_spec::<St>(), key, expected))
    }

    /// Nothing new was appended to a stream key since the last `streamed` step on it.
    pub fn streamed_nothing<St: Stream>(self, stream: St, key: &str) -> Story<WhiteBox, L, X> {
        self.streamed(stream, key, [] as [St::Event; 0])
    }

    fn ask<Q: Query, Next>(
        self,
        input: Q::Input,
        page: Option<PageOptions>,
        expecting: Expecting,
        (shown, expect): (Option<Shown>, QueryExpect),
    ) -> Story<R, Next, X>
    where
        X: CarriesFor<Q::Context, Q>,
    {
        let carried = Some(self.carried.read_by::<Q::Context, Q>());
        self.then_do(|steps| {
            steps.asking(QueryStep {
                query: Key::query::<Q>(),
                input: Val::new(input),
                page,
                expecting,
                shown,
                expect,
                carried,
            })
        })
    }

    /// Ask a query (with the services provided so far, who is asking among
    /// them), and its answer matches `expected`: a value, or a pattern. A
    /// paged query answers its first page, at its default size (as
    /// upstream's `Story.query` without page options).
    pub fn query<Q: Query>(
        self,
        _: Q,
        input: impl Into<Q::Input>,
        expected: impl Matches<Q::Output>,
    ) -> Story<R, (), X>
    where
        X: CarriesFor<Q::Context, Q>,
    {
        let check = matching(expected);
        let expect = answered(check.clone());
        self.ask::<Q, ()>(input.into(), None, Expecting::Answer(check), expect)
    }

    /// Ask a query, and its answer passes `check`: `Err` says why not. A
    /// paged query answers its first page, at its default size.
    pub fn query_is<Q: Query>(
        self,
        _: Q,
        input: impl Into<Q::Input>,
        check: impl Fn(&Q::Output) -> Result<(), String> + 'static,
    ) -> Story<R, (), X>
    where
        X: CarriesFor<Q::Context, Q>,
    {
        let expect = (None, holds::<Q::Output>(check));
        self.ask::<Q, ()>(input.into(), None, Expecting::Holds, expect)
    }

    /// Ask a query, and it refuses the caller: assert with what in a
    /// `rejected` step next, or the story fails.
    pub fn query_rejected<Q: Query>(self, _: Q, input: impl Into<Q::Input>) -> Story<R, Asked<Q>, X>
    where
        X: CarriesFor<Q::Context, Q>,
    {
        let expect = (None, QueryExpect::Rejection);
        self.ask::<Q, Asked<Q>>(input.into(), None, Expecting::Rejection, expect)
    }

    /// Like [`query`](Self::query), asking a paged query for one page: the
    /// driver clamps its `take` to the query's page sizes. A query that
    /// answers one result has no pages:
    ///
    /// ```compile_fail,E0271
    /// # use alchemy_domain_test::prelude::*;
    /// # use alchemy_domain_test::query::PageOptions;
    /// # use bank_domain::{AccountTotal, ForAccount, LedgerRow};
    /// let total = ForAccount { account: Str::new("a-1") };
    /// Story::new().query_rows(AccountTotal, total, PageOptions::new(), [] as [LedgerRow; 0]);
    /// ```
    pub fn query_page<Q: PagedQuery>(
        self,
        _: Q,
        input: impl Into<Q::Input>,
        page: PageOptions,
        expected: impl Matches<Page<Q::Row>>,
    ) -> Story<R, (), X>
    where
        X: CarriesFor<Q::Context, Q>,
    {
        let check = matching(expected);
        let expect = answered(check.clone());
        self.ask::<Q, ()>(input.into(), Some(page), Expecting::Answer(check), expect)
    }

    /// Ask a paged query for a page: its rows are these, each a value or a
    /// pattern, in order, and no more.
    pub fn query_rows<Q: PagedQuery>(
        self,
        _: Q,
        input: impl Into<Q::Input>,
        page: PageOptions,
        rows: impl IntoIterator<Item = impl Matches<Q::Row>>,
    ) -> Story<R, (), X>
    where
        X: CarriesFor<Q::Context, Q>,
    {
        let checks: Vec<_> = rows.into_iter().map(matching).collect();
        let (shown, expect) = rows_of::<Q::Row>(checks.clone());
        let rows = Expecting::Rows { row: short_type_name::<Q::Row>(), checks };
        self.ask::<Q, ()>(input.into(), Some(page), rows, (Some(shown), expect))
    }

    /// Like [`query_is`](Self::query_is), asking a paged query for one page.
    pub fn query_page_is<Q: PagedQuery>(
        self,
        _: Q,
        input: impl Into<Q::Input>,
        page: PageOptions,
        check: impl Fn(&Page<Q::Row>) -> Result<(), String> + 'static,
    ) -> Story<R, (), X>
    where
        X: CarriesFor<Q::Context, Q>,
    {
        let expect = (None, holds::<Page<Q::Row>>(check));
        self.ask::<Q, ()>(input.into(), Some(page), Expecting::Holds, expect)
    }

    /// Like [`query_rejected`](Self::query_rejected), asking a paged query
    /// for one page.
    pub fn query_page_rejected<Q: PagedQuery>(
        self,
        _: Q,
        input: impl Into<Q::Input>,
        page: PageOptions,
    ) -> Story<R, Asked<Q>, X>
    where
        X: CarriesFor<Q::Context, Q>,
    {
        let expect = (None, QueryExpect::Rejection);
        self.ask::<Q, Asked<Q>>(input.into(), Some(page), Expecting::Rejection, expect)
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
        expected: Rc::new(Pattern(expected.clone())),
        matches: Rc::new(move |actual: &Val| {
            actual.downcast_ref::<T>().is_some_and(|actual| expected.matches(actual))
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

fn holds_for<T: 'static>(holds: impl Fn(&T) -> bool + 'static) -> Check {
    Check(Checking::Holds(Rc::new(move |state: &Val| {
        state.downcast_ref::<T>().is_some_and(&holds)
    })))
}
