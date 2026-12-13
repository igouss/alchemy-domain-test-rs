//! Queries: a question a client asks across keys, answered from a store the
//! model's projections write (Query.ts). Where a view is one key's read
//! model, a query is a message, like a command: it declares its input, its
//! result and the rejections it may answer with, and its handler checks who
//! may ask, then reads, scoped to what the caller may see.
//!
//! # Examples
//!
//! A query that answers one result, one that answers a page of rows at a
//! time, at most two, and a story that asks both:
//!
//! ```
//! # use alchemy_domain_test::prelude::*;
//! # use alchemy_domain_test::DefinitionError;
//! # use bank_domain::{Account, AccountEvent};
//! use alchemy_domain_test::query::{Answers, AnswersPages, Ask, Page, PageOptions, PageRequest, Query};
//! use std::convert::Infallible;
//!
//! #[derive(Query)]
//! #[query(output = usize)]
//! struct AccountCount;
//!
//! #[derive(Query)]
//! #[query(rows = String)]
//! struct AccountIds;
//!
//! /// Answers both from the model as it stands; a handler over a projection's
//! /// store holds the store instead.
//! struct Accounts;
//!
//! impl Answers<AccountCount> for Accounts {
//!     fn answer(&self, (): &(), ask: &Ask<'_>) -> Exit<usize, Infallible> {
//!         Exit::Success(ask.world().instances(Account).count())
//!     }
//! }
//!
//! impl AnswersPages<AccountIds> for Accounts {
//!     const MAX_TAKE: u32 = 2;
//!
//!     fn answer_page(&self, (): &(), page: &PageRequest, ask: &Ask<'_>) -> Exit<Page<String>, Infallible> {
//!         let ids = ask.world().instances(Account).map(|(account, _)| account.id().to_string());
//!         let after = |id: &String| page.after.as_ref().is_none_or(|after| id > after);
//!         let mut rest = ids.filter(after).peekable();
//!         let entries: Vec<String> = rest.by_ref().take(page.take as usize).collect();
//!         let cursor = rest.peek().and(entries.last().cloned());
//!         Exit::Success(Page { entries, cursor })
//!     }
//! }
//!
//! #[story]
//! fn main() -> Result<(), DefinitionError> {
//!     let bank = Model::builder("Bank")
//!         .aggregate(Account)
//!         .query(AccountCount, |_| Accounts)
//!         .paged_query(AccountIds, |_| Accounts)
//!         .build()?;
//!     let opened = AccountEvent::AccountOpened { customer_id: "c-1", owner: "sam", tax_id: "t-1" };
//!     Story::new()
//!         .given(&Account::at("a-1"), [opened.clone()])
//!         .given(&Account::at("a-2"), [opened.clone()])
//!         .given(&Account::at("a-3"), [opened])
//!         .query(AccountCount, (), 3)
//!         // A take over the most it answers is clamped to it.
//!         .query_page(AccountIds, (), PageOptions::new().take(5), Page { entries: vec!["a-1", "a-2"], cursor: Some("a-2") })
//!         .query_rows(AccountIds, (), PageOptions::new().after("a-2"), ["a-3".to_string()])
//!         .check_on(&InMemory::new(bank));
//!     Ok(())
//! }
//! ```

use crate::Block;
use crate::Message;
use crate::Timestamp;
use crate::View;
use crate::block::Name;
use crate::context::{Context, ContextKey, asked_without};
use crate::dynamic::{
    AnswerPage, Fault, PageSizes, PageVal, PagedQueryHandler, QueryHandler, QuerySpec, Val, Wait,
};
use crate::model::Services;
use crate::model::World;
use crate::projection::Projection;
use crate::resources::Resources;
use crate::stream::Stream;
use crate::telemetry::{self, ActiveSpan, AttributeValue, SpanContext};
use crate::vault::Sealed;
use crate::{Defect, Exit};
use std::any::TypeId;
use std::fmt;
use std::rc::Rc;

/// Declares a [`Query`](trait@Query) as `#[query(..)]` says: its `input`,
/// `output`, `rejection` and `context`, `()`, `()`,
/// [`Infallible`](std::convert::Infallible) and `()` unless it says; what it
/// `waits` for (`waits(projection = Ledger, view = AccountSummary)`), nothing
/// unless it says; and its `name`, the type's unless it says, as its [`Block`].
/// A paged query (upstream's `paged: true`) says its `rows` instead of its
/// `output`: it answers a [`Page`] of them.
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::query::Query;
/// # use bank_domain::{AddressReply, CurrentActor, Forbidden, Ledger, LedgerRow, OfCustomer};
/// #[derive(Debug, Query)]
/// #[query(input = OfCustomer, output = AddressReply, rejection = Forbidden, context = CurrentActor)]
/// struct CustomerAddress;
///
/// #[derive(Debug, Query)]
/// #[query(name = "Booked", output = i64, waits(projection = Ledger))]
/// struct BookedTotal;
///
/// #[derive(Debug, Query)]
/// #[query(rows = LedgerRow)]
/// struct Movements;
///
/// assert_eq!((CustomerAddress::NAME, BookedTotal::NAME), ("CustomerAddress", "Booked"));
/// ```
///
/// A paged query answers its rows, not an `output`:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::query::Query;
/// # use bank_domain::LedgerRow;
/// #[derive(Debug, Query)]
/// #[query(rows = LedgerRow, output = i64)]
/// struct Movements;
/// ```
///
/// It waits for a projection, a view or a stream:
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::query::Query;
/// # use bank_domain::Account;
/// #[derive(Debug, Query)]
/// #[query(output = i64, waits(aggregate = Account))]
/// struct Total;
/// ```
///
/// A context or a rejection it does not have is left out, not written as
/// its default (`context = ()` or `rejection = Infallible` is refused):
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::query::Query;
/// # use std::convert::Infallible;
/// #[derive(Debug, Query)]
/// #[query(output = i64, rejection = Infallible)]
/// struct Total;
/// ```
#[cfg(feature = "derive")]
pub use alchemy_domain_derive::Query;

/// What a query declares: the input it is asked with, what it
/// answers, and what it refuses a caller with (upstream's `Domain.Query`
/// declaration). A query is a unit type, `struct AccountTotal;`: a story
/// names it by its value, `.query(AccountTotal, input, expected)`.
///
/// Its handler is another type, as upstream's `toLayer` is another value:
/// in a model, one that implements [`Answers`] (one result) or
/// [`AnswersPages`] (a [`Page`] of rows at a time) for it, registered
/// with [`ModelBuilder::query`](crate::model::ModelBuilder::query); in an
/// application, its [`Asks`](crate::driver::Asks) impl. A handler holds the
/// store it reads, as a projection does, and may answer several queries.
///
/// In a story a query reads what the model has committed so far: views and
/// projections run as events commit, so a read is always caught up
/// (upstream's `waitsFor` and `atLeast` have nothing to wait for:
/// [`waits_for`](Self::waits_for) is declared and checked, and changes no answer).
///
/// [`#[derive(Query)]`](macro@Query) declares it from what differs from
/// the defaults; an impl by hand says every item, and its
/// name in an `impl Block`. See [the module's example](crate::query#examples).
pub trait Query: Block + Sized + 'static {
    /// The query's fields: filters, sort orders and scopes are fields too.
    type Input: Message;
    /// What it answers: a value, or for [`AnswersPages`] a [`Page`] of its rows.
    type Output: Message;
    /// What it refuses a caller with; [`Infallible`](std::convert::Infallible) when it refuses no one.
    type Rejection: Message;
    /// The request contexts it is asked with (what upstream's query
    /// middleware `provides`): `()` for none, one
    /// [`RequestContext`](crate::RequestContext), or a tuple of
    /// them. Its handler reads them with [`Ask::context`]; asked without one,
    /// it dies before it is answered.
    type Context: Context;
    /// How it answers each time it is asked (upstream's `paged`): [`Unpaged`], one result, or
    /// [`Paged`], a [`Page`] of its rows, as its `Output`. It decides which handler answers it
    /// in a model: an [`Answers`] or an [`AnswersPages`].
    type Paging: Paging;

    /// The projections, views and streams it reads (upstream's `waitsFor`):
    /// `waits.projection::<Ledger>()`. The model must hold each, or it is
    /// refused (`Total waits for Ledger, which is not in the Domain`). None, unless it says.
    fn waits_for(waits: &mut Waits) {
        let _ = waits;
    }
}

/// What a query waits for, as its [`Query::waits_for`] lists it.
/// See [the module's example](crate::query#examples).
#[derive(Debug, Default)]
pub struct Waits(Vec<(Wait, Option<TypeId>)>);

impl Waits {
    /// It waits for the projection `P`.
    pub fn projection<P: Projection>(&mut self) -> &mut Self {
        self.0.push((Wait::Projection(Name::of_static(P::NAME)), Some(TypeId::of::<P>())));
        self
    }

    /// It waits for the view `V`.
    pub fn view<V: View>(&mut self) -> &mut Self {
        self.0.push((Wait::View(Name::of_static(V::NAME)), Some(TypeId::of::<V>())));
        self
    }

    /// It waits for the stream `S`.
    pub fn stream<S: Stream>(&mut self) -> &mut Self {
        self.0.push((Wait::Stream(Name::of_static(S::NAME)), Some(TypeId::of::<S>())));
        self
    }
}

fn typed_query<Q: Query>(spec: QuerySpec) -> QuerySpec {
    let mut waits = Waits::default();
    Q::waits_for(&mut waits);
    QuerySpec {
        ty: Some(TypeId::of::<Q>()),
        waits: waits.0,
        ..spec.context(Q::Context::declared())
    }
}

#[cfg(feature = "wasm")]
mod binding;
mod paging;

pub use paging::{Page, PageOptions, PageRequest, Paged, Rows, Unpaged};
pub(crate) use paging::{PagedQuery, Paging, UnpagedQuery};

/// A model's handler of the query `Q`, which answers one result: from a
/// store it owns, the table, index or stream a [`Projection`] writes.
/// See [the module's example](crate::query#examples).
pub trait Answers<Q: UnpagedQuery>: 'static {
    /// Answer one request: refuse the caller with `Exit::Failure`, or read
    /// and answer `Exit::Success`. `Exit::Die` is a defect: the story
    /// fails.
    fn answer(&self, input: &Q::Input, ask: &Ask<'_, Q::Context>) -> Exit<Q::Output, Q::Rejection>;
}

/// A model's handler of the paged query `Q` (upstream's `paged: true`),
/// which answers a [`Page`] of its rows at a time, given the page asked for.
/// Its page sizes are options of its implementation, as upstream's
/// `toLayer(build, { take })` is: upstream's, unless it says. The take it is
/// asked for is clamped between 1 and [`MAX_TAKE`](Self::MAX_TAKE), and is
/// [`DEFAULT_TAKE`](Self::DEFAULT_TAKE) when the caller says none.
/// See [the module's example](crate::query#examples).
pub trait AnswersPages<Q: PagedQuery>: 'static {
    /// Rows per page when the caller does not say.
    const DEFAULT_TAKE: u32 = PageSizes::UPSTREAM.default;
    /// The most rows a caller may ask for.
    const MAX_TAKE: u32 = PageSizes::UPSTREAM.max;

    /// Answer one page. Refuse the caller with `Exit::Failure`, or answer the rows and the
    /// cursor of the next page with `Exit::Success`. `Exit::Die` is a
    /// defect: the story fails.
    fn answer_page(
        &self,
        input: &Q::Input,
        page: &PageRequest,
        ask: &Ask<'_, Q::Context>,
    ) -> Exit<Page<Q::Row>, Q::Rejection>;
}

/// What a query's handler reads besides its input.
/// See [the module's example](crate::query#examples).
pub struct Ask<'a, X: Context = ()> {
    pub(crate) world: World<'a>,
    pub(crate) services: &'a Services,
    context: X::Ref<'a>,
    pub(crate) now: Timestamp,
    pub(crate) span: Option<&'a ActiveSpan>,
}

impl<'a> Ask<'a> {
    pub(crate) fn new(
        world: World<'a>,
        services: &'a Services,
        now: Timestamp,
        span: Option<&'a ActiveSpan>,
    ) -> Ask<'a> {
        Ask { world, services, context: (), now, span }
    }
}

impl<X: Context> fmt::Debug for Ask<'_, X> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Ask").field("now", &self.now).finish_non_exhaustive()
    }
}

impl<'a, X: Context> Ask<'a, X> {
    /// The same, for a query that declares the request contexts `Y`.
    ///
    /// # Errors
    /// The first of `Y` the services lack.
    pub(crate) fn declaring<Y: Context>(&self) -> Result<Ask<'a, Y>, ContextKey> {
        Ok(Ask {
            world: self.world,
            services: self.services,
            context: Y::read(self.services)?,
            now: self.now,
            span: self.span,
        })
    }

    /// The model as it stands: aggregates' states, views, streams.
    #[must_use]
    pub fn world(&self) -> &World<'a> {
        &self.world
    }

    /// The request contexts the query declares, as it was asked with them:
    /// `&CurrentActor` for one, a tuple of references for several.
    #[must_use]
    pub fn context(&self) -> X::Ref<'a> {
        self.context
    }

    /// The story's clock.
    #[must_use]
    pub fn now(&self) -> Timestamp {
        self.now
    }

    /// Annotate the query's span (upstream's `annotateCurrentSpan`): set
    /// `key` to `value`, replacing what the key held. Nothing is recorded,
    /// and `value` is never read, unless a tracer records the span.
    pub fn annotate(&self, key: &str, value: impl Into<AttributeValue>) {
        telemetry::annotate(self.span, key, value);
    }

    /// The query's span, when a tracer records it.
    #[must_use]
    pub fn span(&self) -> Option<&SpanContext> {
        self.span.map(ActiveSpan::context)
    }

    /// The value inside a sealed one, opened where it is served (upstream's
    /// `vault.open` in a query): `None` once its subject's key is shredded.
    #[must_use]
    pub fn open<T: Clone>(&self, sealed: &Sealed<T>) -> Option<T> {
        self.world.vault().open(sealed)
    }
}

pub(crate) fn query_spec<Q: UnpagedQuery, H: Answers<Q>>(
    make: impl Fn(&mut Resources) -> H + 'static,
) -> QuerySpec {
    let spec = QuerySpec::single(Q::NAME, move |resources| {
        let handler = make(resources);
        let handler: QueryHandler = Rc::new(move |input: &Val, ask: &Ask<'_>| {
            let ask = declaring::<Q>(ask)?;
            Ok(match input_of::<Q>(input) {
                Ok(input) => handler.answer(input, &ask).erased(),
                Err(defect) => Exit::Die(defect),
            })
        });
        Ok(handler)
    });
    typed_query::<Q>(spec)
}

pub(crate) fn paged_query_spec<Q: PagedQuery, H: AnswersPages<Q>>(
    make: impl Fn(&mut Resources) -> H + 'static,
) -> QuerySpec {
    let spec = QuerySpec::paged(Q::NAME, move |resources| {
        let handler = make(resources);
        let answer: AnswerPage = Rc::new(move |input: &Val, page: &PageRequest, ask: &Ask<'_>| {
            let ask = declaring::<Q>(ask)?;
            Ok(match input_of::<Q>(input) {
                Ok(input) => match handler.answer_page(input, page, &ask) {
                    Exit::Success(page) => Exit::Success(PageVal::new(page)),
                    Exit::Failure(rejection) => Exit::Failure(Val::new(rejection)),
                    Exit::Die(defect) => Exit::Die(defect),
                },
                Err(defect) => Exit::Die(defect),
            })
        });
        let sizes = PageSizes { default: H::DEFAULT_TAKE, max: H::MAX_TAKE };
        Ok(PagedQueryHandler { sizes, answer })
    });
    typed_query::<Q>(spec)
}

/// What `Q`'s handler reads, with the request contexts `Q` declares: the
/// runtime asks it only with every one of them.
fn declaring<'a, Q: Query>(ask: &Ask<'a>) -> Result<Ask<'a, Q::Context>, Fault> {
    ask.declaring().map_err(|missing| Fault::new(asked_without(Q::NAME, &missing).to_string()))
}

fn input_of<Q: Query>(input: &Val) -> Result<&Q::Input, Defect> {
    input
        .downcast_ref::<Q::Input>()
        .ok_or_else(|| Defect::new(format!("{} was asked with another input type", Q::NAME)))
}
