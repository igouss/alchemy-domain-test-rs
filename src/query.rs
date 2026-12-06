//! Queries: a question a client asks across keys, answered from a store the
//! model's projections write (Query.ts). Where a view is one key's read
//! model, a query is a message, like a command: it declares its input, its
//! result and the rejections it may answer with, and its handler checks who
//! may ask, then reads, scoped to what the caller may see.

use crate::dynamic::{
    AnswerPage, Name, PageVal, PagedQueryHandler, QueryHandler, QuerySpec, ServiceKey, Val, Wait,
};
use crate::message::{Defect, Exit};
use crate::message::{Matches, Message};
use crate::model::Services;
use crate::model::World;
use crate::projection::{Projection, Stream};
use crate::resources::Resources;
use crate::telemetry::{self, ActiveSpan, AttributeValue, SpanContext};
use crate::time::Timestamp;
use crate::vault::Sealed;
use crate::view::View;
use std::any::{Any, TypeId};
use std::fmt;
use std::rc::Rc;

/// What a query declares: its name, the input it is asked with, what it
/// answers, and what it refuses a caller with (upstream's `Domain.Query`
/// declaration). Its handler is either [`Answers`], which answers one
/// result, or [`AnswersPages`], which answers a [`Page`] of rows at a time:
/// a type implements this and one of the two, as a projection implements
/// [`Projection`] and [`Projects`](crate::projection::Projects).
///
/// A query holds its store (as a projection does), and a story asks it with
/// the `query` steps. In a story it reads what the model has committed so
/// far: views and projections run as events commit, so a read is always
/// caught up (upstream's `waitsFor` and `atLeast` have nothing to wait for:
/// [`waits_for`](Self::waits_for) is declared and checked, and changes no answer).
pub trait Query: Sized + 'static {
    const NAME: &'static str;
    /// The query's fields: filters, sort orders and scopes are fields too.
    type Input: Message;
    /// What it answers: a value, or for [`AnswersPages`] a [`Page`] of its rows.
    type Output: Message;
    /// What it refuses a caller with; [`Never`](crate::message::Never) when it refuses no one.
    type Rejection: Message;

    /// The projections, views and streams it reads (upstream's `waitsFor`):
    /// `waits.projection::<Ledger>()`. The model must hold each, or it is
    /// refused (`Total waits for Ledger, which is not in the Domain`). None, unless it says.
    fn waits_for(waits: &mut Waits) {
        let _ = waits;
    }
}

/// What a query waits for, as its [`Query::waits_for`] lists it.
#[derive(Default)]
pub struct Waits(Vec<(Wait, Option<TypeId>)>);

impl Waits {
    /// It waits for the projection `P`.
    pub fn projection<P: Projection>(&mut self) -> &mut Self {
        self.0.push((
            Wait::Projection(Name::of_static(P::NAME)),
            Some(TypeId::of::<P>()),
        ));
        self
    }

    /// It waits for the view `V`.
    pub fn view<V: View>(&mut self) -> &mut Self {
        self.0.push((
            Wait::View(Name::of_static(V::NAME)),
            Some(TypeId::of::<V>()),
        ));
        self
    }

    /// It waits for the stream `S`.
    pub fn stream<S: Stream>(&mut self) -> &mut Self {
        self.0.push((
            Wait::Stream(Name::of_static(S::NAME)),
            Some(TypeId::of::<S>()),
        ));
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
        ..spec
    }
}

/// The handler of a query that answers one result: a question answered from
/// a store you own, the table, index or stream a
/// [`Projection`] writes.
pub trait Answers: Query {
    /// Answer one request: refuse the caller with `Exit::Failure`, or read
    /// and answer `Exit::Success`. `Exit::Die` is a defect: the story
    /// fails.
    fn answer(&self, input: &Self::Input, ask: &Ask<'_>) -> Exit<Self::Output, Self::Rejection>;
}

/// The handler of a query that answers a page of rows at a time (upstream's
/// `paged: true`): its `Output` is a [`Page`] of its `Row`s, and its
/// handler is given the page asked for.
pub trait AnswersPages: Query<Output = Page<Self::Row>> {
    /// One row of a page.
    type Row: Message;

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
        input: &Self::Input,
        page: &PageRequest,
        ask: &Ask<'_>,
    ) -> Exit<Page<Self::Row>, Self::Rejection>;
}

/// A query that answers pages of rows: one whose `Output` is a [`Page`] of
/// its rows, whatever answers it (an [`AnswersPages`] handler in a model, a
/// paged handler of a [`DriverBuilder`](crate::driver::DriverBuilder)).
/// Every such query is one: there is nothing to implement.
pub trait PagedQuery: Query<Output = Page<Self::Row>> {
    /// One row of a page.
    type Row: Message;
}

impl<Q, Row> PagedQuery for Q
where
    Q: Query<Output = Page<Row>>,
    Row: Message,
{
    type Row = Row;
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
    pub const DEFAULT: Take = Take {
        default: 50,
        max: 500,
    };

    /// How many rows a caller asking for `take` gets: the default when it
    /// does not say, else `take` between 1 and the maximum.
    #[must_use]
    pub fn clamp(&self, take: Option<i64>) -> u32 {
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
    pub entries: Vec<Row>,
    /// Pass as `after` for the next page; `None` on the last. The store
    /// chooses its encoding.
    pub cursor: Option<String>,
}

/// How a story asks a paged query: from which cursor, and how many rows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageOptions {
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
/// the services the story provided (who is asking), and the time.
pub struct Ask<'a> {
    pub(crate) world: World<'a>,
    pub(crate) services: &'a Services,
    pub(crate) now: Timestamp,
    /// The query's span, when the run records one.
    pub(crate) span: Option<&'a ActiveSpan>,
}

impl<'a> Ask<'a> {
    /// The model as it stands: aggregates' states, views, streams.
    #[must_use]
    pub fn world(&self) -> &World<'a> {
        &self.world
    }

    /// A service the story provided, by its type: who is asking, say.
    #[must_use]
    pub fn get<T: 'static>(&self) -> Option<&T> {
        self.services.get::<T>()
    }

    /// The service the story provided under a key, whatever its type.
    #[must_use]
    pub fn service(&self, key: &ServiceKey) -> Option<&dyn Any> {
        self.services.service(key)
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
            && self
                .0
                .iter()
                .zip(&actual.entries)
                .all(|(m, row)| m.matches(row))
    }
}

/// A query that answers one result, which the model builds per run with
/// `make`, lowered: it is asked with a value of `Q::Input`, and answers
/// `Q::Output` or `Q::Rejection`.
pub(crate) fn query_spec<Q: Answers>(make: impl Fn(&mut Resources) -> Q + 'static) -> QuerySpec {
    single_spec::<Q, _>(move |resources| {
        let query = make(resources);
        move |input: &Q::Input, ask: &Ask<'_>| query.answer(input, ask)
    })
}

/// A query declared elsewhere, answered by `answer` in every run, lowered.
pub(crate) fn query_by_spec<Q: Query>(
    answer: impl Fn(&Q::Input, &Ask<'_>) -> Exit<Q::Output, Q::Rejection> + 'static,
) -> QuerySpec {
    let answer = Rc::new(answer);
    single_spec::<Q, _>(move |_| {
        let answer = answer.clone();
        move |input: &Q::Input, ask: &Ask<'_>| answer(input, ask)
    })
}

/// A query that answers one result, its handler built per run by `build`.
fn single_spec<Q: Query, A>(build: impl Fn(&mut Resources) -> A + 'static) -> QuerySpec
where
    A: Fn(&Q::Input, &Ask<'_>) -> Exit<Q::Output, Q::Rejection> + 'static,
{
    let spec = QuerySpec::single(Q::NAME, move |resources| {
        let answer = build(resources);
        let handler: QueryHandler = Rc::new(move |input: &Val, ask: &Ask<'_>| {
            Ok(match input_of::<Q>(input) {
                Ok(input) => answer_of(answer(input, ask)),
                Err(defect) => Exit::Die(defect),
            })
        });
        Ok(handler)
    });
    typed_query::<Q>(spec)
}

/// A paged query, which the model builds per run with `make`, lowered: each
/// run's page sizes are those of the value it built.
pub(crate) fn paged_query_spec<Q: AnswersPages>(
    make: impl Fn(&mut Resources) -> Q + 'static,
) -> QuerySpec {
    paged_spec::<Q, _>(move |resources| {
        let query = make(resources);
        let take = query.take();
        let answer = move |input: &Q::Input, page: &PageRequest, ask: &Ask<'_>| {
            query.answer_page(input, page, ask)
        };
        (take, answer)
    })
}

/// A paged query declared elsewhere, answered by `answer` in every run with
/// these page sizes, lowered.
pub(crate) fn paged_query_by_spec<Q: PagedQuery>(
    take: Take,
    answer: impl Fn(&Q::Input, &PageRequest, &Ask<'_>) -> Exit<Page<Q::Row>, Q::Rejection> + 'static,
) -> QuerySpec {
    let answer = Rc::new(answer);
    paged_spec::<Q, _>(move |_| {
        let answer = answer.clone();
        let answer =
            move |input: &Q::Input, page: &PageRequest, ask: &Ask<'_>| answer(input, page, ask);
        (take, answer)
    })
}

/// A paged query, its page sizes and handler built per run by `build`.
fn paged_spec<Q: PagedQuery, A>(build: impl Fn(&mut Resources) -> (Take, A) + 'static) -> QuerySpec
where
    A: Fn(&Q::Input, &PageRequest, &Ask<'_>) -> Exit<Page<Q::Row>, Q::Rejection> + 'static,
{
    let spec = QuerySpec::paged(Q::NAME, move |resources| {
        let (take, answer) = build(resources);
        let answer: AnswerPage = Rc::new(move |input: &Val, page: &PageRequest, ask: &Ask<'_>| {
            Ok(match input_of::<Q>(input) {
                Ok(input) => match answer(input, page, ask) {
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

/// The input a story asked `Q` with, as `Q`'s type.
fn input_of<Q: Query>(input: &Val) -> Result<&Q::Input, Defect> {
    input
        .downcast_ref::<Q::Input>()
        .ok_or_else(|| Defect::new(format!("{} was asked with another input type", Q::NAME)))
}

/// A query's answer, as the runtime holds it.
fn answer_of<O: Message, R: Message>(exit: Exit<O, R>) -> Exit<Val, Val> {
    match exit {
        Exit::Success(output) => Exit::Success(Val::new(output)),
        Exit::Failure(rejection) => Exit::Failure(Val::new(rejection)),
        Exit::Die(defect) => Exit::Die(defect),
    }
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
