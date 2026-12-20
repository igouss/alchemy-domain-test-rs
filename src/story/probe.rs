//! What a check reads a system through: its queries, asked in the session
//! a story or a verification runs, typed by each query's own types and by
//! what the story carries.

use crate::context::{CarriesFor, Context};
use crate::driver::{Driver, DriverFuture};
use crate::dynamic::{Key, Val};
use crate::message::short_type_name;
use crate::model::Services;
use crate::query::{Page, PageOptions, PagedQuery, Query};
use crate::{Defect, Exit, Message};
use std::fmt;
use std::rc::Rc;

use super::{Carrying, Probing};

/// Asks a system's queries, typed, in the session a story's [`holds`](crate::Story::holds)
/// step or a driver verification's invariant runs in. A check reads the
/// system only through it, so one check holds of every driver of the system.
///
/// It is typed by what the story carries, `X`, as the story's own steps
/// are: a query that declares a request context is asked with what `X`
/// carries of it, and one that declares what `X` does not carry does not
/// compile. A driver verification's invariant and a story's
/// [`holds_as_provided`](crate::Story::holds_as_provided) carry nothing
/// typed: their probe is a `Probe<'_, AsProvided>`, which asks with the
/// values the run provided last, and a query of what they lack dies as the
/// system does.
///
/// A query that dies (the driver has no handler for it, its handler
/// died, it answered a value of another type) is a death of the system,
/// whatever the check makes of the [`Unanswered::Died`] it is handed:
/// the step fails, and a verification breaks "the system never dies".
///
/// A probe only asks: what it asks must not change the system.
/// See [`AsProvided`'s example](crate::story::AsProvided#examples).
pub struct Probe<'a, X = ()> {
    session: &'a mut dyn Session,
    died: Option<Defect>,
    carried: Carrying<X>,
}

/// What a dynamic check's [`Probe`] carries: nothing of its own, so it
/// asks each query with what the run provided, and one of what the run
/// lacks dies at run time. A driver verification's invariant and a story's
/// [`holds_as_provided`](crate::Story::holds_as_provided) are given a
/// `Probe<'_, AsProvided>`, so one check, written once, is either.
///
/// # Examples
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::story::{AsProvided, Probe, Unanswered, Violation};
/// # use bank_domain::*;
/// #[story]
/// async fn the_total_is_answered(probe: &mut Probe<'_, AsProvided>) -> Result<(), Violation> {
///     probe.query(AccountTotal, ForAccount { account: "a-1" }).await?;
///     Ok(())
/// }
///
/// /// Whoever asks is shown no other customer's address.
/// #[story]
/// async fn no_other_address_is_shown(probe: &mut Probe<'_, AsProvided>) -> Result<(), Violation> {
///     match probe.query(CustomerAddress, OfCustomer { customer_id: "kim" }).await {
///         Err(Unanswered::Rejected(Forbidden { .. })) => Ok(()),
///         Ok(shown) => Err(Violation::new(format!("kim's address was shown: {shown:?}"))),
///         Err(died) => Err(died.into()),
///     }
/// }
///
/// #[story]
/// fn main() -> Result<(), DefinitionError> {
///     Story::new()
///         .provide(CurrentActor::Customer("sam"))
///         .holds_as_provided("TheTotalIsAnswered", the_total_is_answered)
///         .holds_as_provided("NoOtherAddressIsShown", no_other_address_is_shown)
///         .check_on(&InMemory::new(bank()?));
///     Ok(())
/// }
/// ```
#[derive(Debug)]
pub struct AsProvided;

impl<X: Context, W: 'static> CarriesFor<X, W> for AsProvided {
    fn carried_for(&self) -> Services {
        Services::default()
    }
}

impl<X> fmt::Debug for Probe<'_, X> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Probe").field("died", &self.died).finish_non_exhaustive()
    }
}

impl<X> Probe<'_, X> {
    /// Ask the query `Q`: its answer, or how it was not answered. A paged
    /// query answers its first page, at its default size.
    ///
    /// # Errors
    /// The query refused the caller with its rejection, or died.
    pub async fn query<Q: Query>(
        &mut self,
        _: Q,
        input: Q::Input,
    ) -> Result<Q::Output, Unanswered<Q>>
    where
        X: CarriesFor<Q::Context, Q>,
    {
        self.asking::<Q, Q::Output>(input, PageOptions::new()).await
    }

    /// Ask the paged query `Q` for one page: the driver clamps its `take`
    /// to the query's page sizes.
    ///
    /// # Errors
    /// The query refused the caller with its rejection, or died.
    pub async fn query_page<Q: PagedQuery>(
        &mut self,
        _: Q,
        input: Q::Input,
        page: PageOptions,
    ) -> Result<Page<Q::Row>, Unanswered<Q>>
    where
        X: CarriesFor<Q::Context, Q>,
    {
        self.asking::<Q, Page<Q::Row>>(input, page).await
    }

    async fn asking<Q: Query, T: Message>(
        &mut self,
        input: Q::Input,
        page: PageOptions,
    ) -> Result<T, Unanswered<Q>>
    where
        X: CarriesFor<Q::Context, Q>,
    {
        let input = Val::new(input);
        let carried = self.carried.read_by::<Q::Context, Q>();
        let asked = self.session.ask(&Key::query::<Q>(), &input, &page, &carried).await;
        match asked {
            Exit::Success(answer) => match answer.downcast_ref::<T>() {
                Some(answer) => Ok(answer.clone()),
                None => self.dies(Defect::new(format!(
                    "{} answered a {}, not a {}",
                    Q::NAME,
                    answer.tag(),
                    short_type_name::<T>()
                ))),
            },
            Exit::Failure(rejection) => match rejection.downcast_ref::<Q::Rejection>() {
                Some(rejection) => Err(Unanswered::Rejected(rejection.clone())),
                None => self.dies(Defect::new(format!(
                    "{} was rejected with a {}, not a {}",
                    Q::NAME,
                    rejection.tag(),
                    short_type_name::<Q::Rejection>()
                ))),
            },
            Exit::Die(defect) => self.dies(defect),
        }
    }

    fn dies<T, Q: Query>(&mut self, defect: Defect) -> Result<T, Unanswered<Q>> {
        if self.died.is_none() {
            self.died = Some(defect.clone());
        }
        Err(Unanswered::Died(defect))
    }
}

/// How a query a [`Probe`] asked was not answered. `?` turns it into the
/// check's [`Violation`], which says so.
/// See [`AsProvided`'s example](crate::story::AsProvided#examples).
pub enum Unanswered<Q: Query> {
    /// It refused the caller, with its rejection.
    Rejected(Q::Rejection),
    /// It died: the system did, whatever the check makes of it.
    Died(Defect),
}

/// `TodoById was rejected with NoSuchTodo { id: "t-9" }`, or `TodoById died: ...`.
impl<Q: Query> fmt::Display for Unanswered<Q> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unanswered::Rejected(rejection) => {
                write!(
                    f,
                    "{} was rejected with {}",
                    Q::NAME,
                    crate::message::value::code(rejection)
                )
            }
            Unanswered::Died(defect) => write!(f, "{} died: {defect}", Q::NAME),
        }
    }
}

impl<Q: Query> fmt::Debug for Unanswered<Q> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unanswered::Rejected(rejection) => f.debug_tuple("Rejected").field(rejection).finish(),
            Unanswered::Died(defect) => f.debug_tuple("Died").field(defect).finish(),
        }
    }
}

impl<Q: Query> Clone for Unanswered<Q> {
    fn clone(&self) -> Self {
        match self {
            Unanswered::Rejected(rejection) => Unanswered::Rejected(rejection.clone()),
            Unanswered::Died(defect) => Unanswered::Died(defect.clone()),
        }
    }
}

impl<Q: Query> PartialEq for Unanswered<Q> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Unanswered::Rejected(a), Unanswered::Rejected(b)) => a == b,
            (Unanswered::Died(a), Unanswered::Died(b)) => a == b,
            _ => false,
        }
    }
}

impl<Q: Query> Eq for Unanswered<Q> where Q::Rejection: Eq {}

impl<Q: Query> std::error::Error for Unanswered<Q> {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Unanswered::Died(defect) => Some(defect),
            Unanswered::Rejected(_) => None,
        }
    }
}

/// Why a check of what a system holds does not hold: what a story's
/// [`holds`](crate::Story::holds) step, or a driver verification's
/// [`invariant`](crate::Verify::invariant), fails with. `?` makes one
/// of a query the check asked that was not answered; `.into()` one of a message.
/// See [`AsProvided`'s example](crate::story::AsProvided#examples).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Violation(String);

impl Violation {
    /// A violation that says `why`: what the report shows the check failed with.
    #[must_use]
    pub fn new(why: impl Into<String>) -> Violation {
        Violation(why.into())
    }

    /// What the violation says.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for Violation {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Violation {}

impl<Q: Query> From<Unanswered<Q>> for Violation {
    fn from(unanswered: Unanswered<Q>) -> Violation {
        Violation(unanswered.to_string())
    }
}

impl From<String> for Violation {
    fn from(why: String) -> Violation {
        Violation(why)
    }
}

impl From<&str> for Violation {
    fn from(why: &str) -> Violation {
        Violation(why.to_string())
    }
}

/// A check of what a system holds, run in a session: `Ok` when it holds,
/// or why not; the defect a query it asked died with comes first, whatever
/// the check said. Its probing is what its probe was made to ask with.
#[derive(Clone)]
pub(crate) struct ProbeCheck {
    check: Erased,
    probing: Probing,
}

/// Why a [`ProbeCheck`] did not hold: the check reported a violation, or a query it asked died.
pub(crate) enum ProbeFailure {
    Violated(Violation),
    Died(Defect),
}

type Checked = Result<(), ProbeFailure>;
type Erased = Rc<dyn for<'s> Fn(&'s mut dyn Session) -> DriverFuture<'s, Checked>>;

impl ProbeCheck {
    /// What its probe asks with, as the check was made.
    pub(crate) fn probing(&self) -> Probing {
        self.probing
    }

    pub(crate) fn run<'s>(&self, session: &'s mut dyn Session) -> DriverFuture<'s, Checked> {
        (self.check)(session)
    }
}

fn erase<X: 'static>(
    carried: Carrying<X>,
    probing: Probing,
    check: impl AsyncFn(&mut Probe<'_, X>) -> Result<(), Violation> + 'static,
) -> ProbeCheck {
    let check = Rc::new(check);
    let erased: Erased = Rc::new(move |session| {
        let (check, carried) = (check.clone(), carried.clone());
        Box::pin(async move {
            let mut probe = Probe { session, died: None, carried };
            let holds = check(&mut probe).await;
            if let Some(defect) = probe.died {
                return Err(ProbeFailure::Died(defect));
            }
            holds.map_err(ProbeFailure::Violated)
        })
    });
    ProbeCheck { check: erased, probing }
}

/// An `async` check, erased: its probe asks with what `carried` carries of
/// what each query declares, laid over the session's services.
pub(crate) fn probe_check<X: 'static>(
    carried: Carrying<X>,
    check: impl AsyncFn(&mut Probe<'_, X>) -> Result<(), Violation> + 'static,
) -> ProbeCheck {
    erase(carried, Probing::Carried, check)
}

/// A dynamic check, erased: its probe asks with what the run provided.
pub(crate) fn as_provided(
    check: impl AsyncFn(&mut Probe<'_, AsProvided>) -> Result<(), Violation> + 'static,
) -> ProbeCheck {
    erase(Carrying::Value(Rc::new(AsProvided)), Probing::AsProvided, check)
}

/// What a probe asks through: the system's queries, in one of its sessions,
/// with the services provided so far and what a query takes of what the
/// story carries laid over them.
pub(crate) trait Session {
    fn ask<'b>(
        &'b mut self,
        query: &'b Key,
        input: &'b Val,
        page: &'b PageOptions,
        carried: &'b Services,
    ) -> DriverFuture<'b, Exit<Val, Val>>;
}

pub(crate) struct InSession<'s, D: Driver> {
    pub(crate) driver: &'s D,
    pub(crate) session: &'s mut D::Session,
    pub(crate) services: &'s Services,
}

impl<D: Driver> Session for InSession<'_, D> {
    fn ask<'b>(
        &'b mut self,
        query: &'b Key,
        input: &'b Val,
        page: &'b PageOptions,
        carried: &'b Services,
    ) -> DriverFuture<'b, Exit<Val, Val>> {
        Box::pin(async move {
            let services = self.services.clone().overlaid(carried);
            self.driver.query(self.session, query, input, page, &services).await
        })
    }
}

/// Run a named check in a session: why it does not hold, when it does not.
pub(crate) async fn check_holds<'n>(
    name: &'n str,
    check: &ProbeCheck,
    session: &mut dyn Session,
) -> Result<(), NotHeld<'n>> {
    match check.run(session).await {
        Ok(()) => Ok(()),
        Err(ProbeFailure::Violated(why)) => Err(NotHeld::Violated { name, why }),
        Err(ProbeFailure::Died(defect)) => Err(NotHeld::Died { name, defect }),
    }
}

/// Why a named check does not hold: it says why, or a query it asked died.
pub(crate) enum NotHeld<'n> {
    Violated { name: &'n str, why: Violation },
    Died { name: &'n str, defect: Defect },
}

impl fmt::Display for NotHeld<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NotHeld::Violated { name, why } => write!(f, "{name} does not hold: {why}"),
            NotHeld::Died { name, defect } => write!(f, "{name} asked a query that died: {defect}"),
        }
    }
}
