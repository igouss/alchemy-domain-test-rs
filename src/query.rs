//! Queries: a question a client asks across keys, answered from a store the
//! model's projections write (Query.ts). Where a view is one key's read
//! model, a query is a message, like a command: it declares its input, its
//! result and the rejections it may answer with, and its handler checks who
//! may ask, then reads, scoped to what the caller may see.

use crate::block::Block;
use crate::block::Name;
use crate::context::{Context, ContextKey, asked_without};
#[cfg(feature = "wasm")]
use crate::dynamic::ServiceKey;
use crate::dynamic::{
    AnswerPage, Fault, PageVal, PagedQueryHandler, QueryHandler, QuerySpec, Val, Wait,
};
use crate::message::{Defect, Exit};
use crate::message::{Matches, Message};
use crate::model::Services;
use crate::model::World;
use crate::projection::Projection;
use crate::resources::Resources;
use crate::stream::Stream;
use crate::telemetry::{self, ActiveSpan, AttributeValue, SpanContext};
use crate::time::Timestamp;
use crate::vault::Sealed;
use crate::view::View;
#[cfg(feature = "wasm")]
use std::any::Any;
use std::any::TypeId;
use std::fmt;
use std::rc::Rc;

/// Declares a [`Query`](trait@Query) as `#[query(..)]` says: its `input`,
/// `output`, `rejection` and `context`, `()`, `()`,
/// [`Never`](crate::message::Never) and `()` unless it says; what it
/// `waits` for (`waits(projection = Ledger, view = AccountSummary)`), nothing
/// unless it says; and its `name`, the type's unless it says, as its [`Block`].
/// A paged query (upstream's `paged: true`) says its `rows` instead of its
/// `output`: it answers a [`Page`] of them, and is a [`PagedQuery`]; any other
/// is an [`UnpagedQuery`].
///
/// ```
/// # use alchemy_domain_test::prelude::*;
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
/// # use bank_domain::Account;
/// #[derive(Debug, Query)]
/// #[query(output = i64, waits(aggregate = Account))]
/// struct Total;
/// ```
///
/// A context or a rejection it does not have is left out, not written as
/// its default (`context = ()` or `rejection = Never` is refused):
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// #[derive(Debug, Query)]
/// #[query(output = i64, rejection = Never)]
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
/// name in an `impl Block`.
pub trait Query: Block + Sized + 'static {
    /// The query's fields: filters, sort orders and scopes are fields too.
    type Input: Message;
    /// What it answers: a value, or for [`AnswersPages`] a [`Page`] of its rows.
    type Output: Message;
    /// What it refuses a caller with; [`Never`](crate::message::Never) when it refuses no one.
    type Rejection: Message;
    /// The request contexts it is asked with (what upstream's query
    /// middleware `provides`): `()` for none, one
    /// [`RequestContext`](crate::context::RequestContext), or a tuple of
    /// them. Its handler reads them with [`Ask::context`]; asked without one,
    /// it dies before it is answered.
    type Context: Context;
    /// How it answers each time it is asked (upstream's `paged`): [`Unpaged`], one result, or
    /// [`Paged`], a [`Page`] of its rows, as its `Output`. It decides which handler answers it
    /// in a model: an [`Answers`] (an [`UnpagedQuery`]) or an [`AnswersPages`] (a [`PagedQuery`]).
    type Paging: Paging;

    /// The projections, views and streams it reads (upstream's `waitsFor`):
    /// `waits.projection::<Ledger>()`. The model must hold each, or it is
    /// refused (`Total waits for Ledger, which is not in the Domain`). None, unless it says.
    fn waits_for(waits: &mut Waits) {
        let _ = waits;
    }
}

/// What a query waits for, as its [`Query::waits_for`] lists it.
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

/// `Q`'s spec, with its type and what it waits for.
fn typed_query<Q: Query>(spec: QuerySpec) -> QuerySpec {
    let mut waits = Waits::default();
    Q::waits_for(&mut waits);
    QuerySpec {
        ty: Some(TypeId::of::<Q>()),
        waits: waits.0,
        ..spec.context(Q::Context::declared())
    }
}

mod paging;

pub use paging::{Paged, PagedQuery, Paging, Unpaged, UnpagedQuery};

/// A model's handler of the query `Q`, which answers one result: from a
/// store it owns, the table, index or stream a [`Projection`] writes.
pub trait Answers<Q: UnpagedQuery>: 'static {
    /// Answer one request: refuse the caller with `Exit::Failure`, or read
    /// and answer `Exit::Success`. `Exit::Die` is a defect: the story
    /// fails.
    fn answer(&self, input: &Q::Input, ask: &Ask<'_, Q::Context>) -> Exit<Q::Output, Q::Rejection>;
}

/// A model's handler of the paged query `Q` (upstream's `paged: true`),
/// which answers a [`Page`] of its rows at a time, given the page asked for.
pub trait AnswersPages<Q: PagedQuery>: 'static {
    /// Its page sizes, an option of its implementation as upstream's
    /// `toLayer(build, { take })` is: read once from the value each run
    /// builds. Upstream's defaults, [`Take::DEFAULT`], unless it says.
    fn take(&self) -> Take {
        Take::DEFAULT
    }

    /// Answer one page: `page.take` is already clamped to [`take`](Self::take).
    /// Refuse the caller with `Exit::Failure`, or answer the rows and the
    /// cursor of the next page with `Exit::Success`. `Exit::Die` is a
    /// defect: the story fails.
    fn answer_page(
        &self,
        input: &Q::Input,
        page: &PageRequest,
        ask: &Ask<'_, Q::Context>,
    ) -> Exit<Page<Q::Row>, Q::Rejection>;
}

/// Page size limits of a paged query.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Take {
    /// Rows per page when the caller does not say.
    pub default: u32,
    /// The most rows a caller may ask for.
    pub max: u32,
}

impl Take {
    /// Upstream's defaults: 50 rows a page, 500 at most.
    pub const DEFAULT: Take = Take { default: 50, max: 500 };

    /// How many rows a caller asking for `take` gets: the default when it
    /// does not say, else `take` between 1 and the maximum.
    #[must_use]
    pub fn clamp(self, take: Option<i64>) -> u32 {
        let max = self.max.max(1);
        match take {
            None => self.default.clamp(1, max),
            Some(take) => u32::try_from(take.clamp(1, i64::from(max))).unwrap_or(max),
        }
    }
}

impl Default for Take {
    fn default() -> Self {
        Take::DEFAULT
    }
}

/// The page a paged query's handler is asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageRequest {
    /// The cursor of the previous page; `None` for the first.
    pub after: Option<String>,
    /// How many rows to answer at most, already clamped.
    pub take: u32,
}

/// A page of a paged query's rows.
#[derive(Clone, Debug, PartialEq)]
pub struct Page<Row> {
    /// The page's rows, in the store's order: at most the `take` asked for.
    pub entries: Vec<Row>,
    /// Pass as `after` for the next page; `None` on the last. The store
    /// chooses its encoding.
    pub cursor: Option<String>,
}

/// How a story asks a paged query: from which cursor, and how many rows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageOptions {
    /// The `cursor` of the page before the one asked for; `None` for the first page.
    pub after: Option<String>,
    /// Clamped to the query's limits; `None`: its default.
    pub take: Option<i64>,
}

impl PageOptions {
    /// The first page, at the query's default size.
    #[must_use]
    pub fn new() -> Self {
        PageOptions::default()
    }

    /// The page after this cursor.
    #[must_use]
    pub fn after(mut self, cursor: impl Into<String>) -> Self {
        self.after = Some(cursor.into());
        self
    }

    /// This many rows, clamped to the query's limits.
    #[must_use]
    pub fn take(mut self, take: i64) -> Self {
        self.take = Some(take);
        self
    }
}

/// What a query's handler reads besides its input: the model as it stands,
/// the request contexts `X` the query declares (who is asking), and the time.
pub struct Ask<'a, X: Context = ()> {
    pub(crate) world: World<'a>,
    pub(crate) services: &'a Services,
    context: X::Ref<'a>,
    pub(crate) now: Timestamp,
    /// The query's span, when the run records one.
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

    /// The service provided under `name`, whatever its type: how a host
    /// whose services are named at run time reads one.
    #[must_use]
    #[cfg(feature = "wasm")]
    pub(crate) fn named(&self, name: &Name) -> Option<&dyn Any> {
        self.services.service(&ServiceKey::Named(name.clone()))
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

/// What a `query_rows` step expects of a page: these rows, each a value or a
/// pattern, in order, and no more. Its `Debug` form is the list.
pub struct Rows<M>(pub Vec<M>);

impl<M: fmt::Debug> fmt::Debug for Rows<M> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(&self.0).finish()
    }
}

impl<Row, M: Matches<Row>> Matches<Page<Row>> for Rows<M> {
    fn matches(&self, actual: &Page<Row>) -> bool {
        self.0.len() == actual.entries.len()
            && self.0.iter().zip(&actual.entries).all(|(m, row)| m.matches(row))
    }
}

/// The query `Q`, answered by the handler the model builds per run with
/// `make`, lowered: it is asked with a value of `Q::Input`, and answers
/// `Q::Output` or `Q::Rejection`.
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

/// The paged query `Q`, answered by the handler the model builds per run
/// with `make`, lowered: each run's page sizes are those of the handler it built.
pub(crate) fn paged_query_spec<Q: PagedQuery, H: AnswersPages<Q>>(
    make: impl Fn(&mut Resources) -> H + 'static,
) -> QuerySpec {
    let spec = QuerySpec::paged(Q::NAME, move |resources| {
        let handler = make(resources);
        let take = handler.take();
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
        Ok(PagedQueryHandler { take, answer })
    });
    typed_query::<Q>(spec)
}

/// What `Q`'s handler reads, with the request contexts `Q` declares: the
/// runtime asks it only with every one of them.
fn declaring<'a, Q: Query>(ask: &Ask<'a>) -> Result<Ask<'a, Q::Context>, Fault> {
    ask.declaring().map_err(|missing| Fault::new(asked_without(Q::NAME, &missing).to_string()))
}

/// The input a story asked `Q` with, as `Q`'s type.
fn input_of<Q: Query>(input: &Val) -> Result<&Q::Input, Defect> {
    input
        .downcast_ref::<Q::Input>()
        .ok_or_else(|| Defect::new(format!("{} was asked with another input type", Q::NAME)))
}

impl<Row: crate::message::Message> crate::message::Message for Page<Row> {
    fn tag(&self) -> &'static str {
        "Page"
    }
    fn seal(&mut self, seal: &mut crate::vault::Seal) {
        crate::message::Message::seal(&mut self.entries, seal);
    }
    fn unsealed(&self) -> Option<&str> {
        crate::message::Message::unsealed(&self.entries)
    }
}
