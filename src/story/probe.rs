//! What a check reads a system through: its queries, asked in the session
//! a story or a verification runs, typed by each query's own types.

use crate::driver::{Driver, DriverFuture};
use crate::dynamic::{Key, Val};
use crate::message::{Defect, Exit, Message, short_type_name};
use crate::model::Services;
use crate::query::{Page, PageOptions, PagedQuery, Query};
use std::fmt;
use std::rc::Rc;

/// Asks a system's queries, typed, in the session a story's [`holds`](super::Story::holds)
/// step or a driver verification's invariant runs in, with the services
/// provided so far. A check reads the system only through it, so one
/// check holds of every driver of the system.
///
/// A query that dies (the driver has no handler for it, its handler
/// died, it answered a value of another type) is a death of the system,
/// whatever the check makes of the [`Unanswered::Died`] it is handed:
/// the step fails, and a verification breaks "the system never dies".
///
/// A probe only asks: what it asks must not change the system.
pub struct Probe<'a> {
    session: &'a mut dyn Session,
    died: Option<Defect>,
}

impl fmt::Debug for Probe<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Probe").field("died", &self.died).finish_non_exhaustive()
    }
}

impl<'a> Probe<'a> {
    pub(crate) fn new(session: &'a mut dyn Session) -> Probe<'a> {
        Probe { session, died: None }
    }

    /// The first defect a query it asked died with, if one did.
    pub(crate) fn died(self) -> Option<Defect> {
        self.died
    }

    /// Ask the query `Q`: its answer, or how it was not answered. A paged
    /// query answers its first page, at its default size.
    ///
    /// # Errors
    /// The query refused the caller with its rejection, or died.
    pub async fn query<Q: Query>(
        &mut self,
        _: Q,
        input: Q::Input,
    ) -> Result<Q::Output, Unanswered<Q>> {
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
    ) -> Result<Page<Q::Row>, Unanswered<Q>> {
        self.asking::<Q, Page<Q::Row>>(input, page).await
    }

    async fn asking<Q: Query, T: Message>(
        &mut self,
        input: Q::Input,
        page: PageOptions,
    ) -> Result<T, Unanswered<Q>> {
        let input = Val::new(input);
        let asked = self.session.ask(&Key::query::<Q>(), &input, &page).await;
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
                write!(f, "{} was rejected with {rejection:?}", Q::NAME)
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

impl<Q: Query> std::error::Error for Unanswered<Q> {}

/// Why a check of what a system holds does not hold: what a story's
/// [`holds`](super::Story::holds) step, or a driver verification's
/// [`invariant`](crate::verify::Verify::invariant), fails with. `?` makes one
/// of a query the check asked that was not answered; `.into()` one of a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Violation(String);

impl Violation {
    /// A violation that says `why`: what the report shows the check failed with.
    pub fn new(why: impl Into<String>) -> Violation {
        Violation(why.into())
    }
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Violation {}

/// `TodoById was rejected with NoSuchTodo { id: "t-9" }`, or `TodoById died: ...`.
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

/// A check of what a system holds, through a probe.
pub(crate) type ProbeCheck =
    Rc<dyn for<'p, 'q> Fn(&'p mut Probe<'q>) -> DriverFuture<'p, Result<(), Violation>>>;

/// An `async` check, erased.
pub(crate) fn probe_check(
    check: impl AsyncFn(&mut Probe<'_>) -> Result<(), Violation> + 'static,
) -> ProbeCheck {
    let check = Rc::new(check);
    checking(move |probe| {
        let check = check.clone();
        Box::pin(async move { check(probe).await })
    })
}

// The erased check, its closure's lifetimes tied as the type says.
fn checking<F>(check: F) -> ProbeCheck
where
    F: for<'p, 'q> Fn(&'p mut Probe<'q>) -> DriverFuture<'p, Result<(), Violation>> + 'static,
{
    Rc::new(check)
}

/// What a probe asks through: the system's queries, in one of its sessions.
pub(crate) trait Session {
    fn ask<'b>(
        &'b mut self,
        query: &'b Key,
        input: &'b Val,
        page: &'b PageOptions,
    ) -> DriverFuture<'b, Exit<Val, Val>>;
}

/// A driver's session, and the services its queries are asked with.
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
    ) -> DriverFuture<'b, Exit<Val, Val>> {
        self.driver.query(self.session, query, input, page, self.services)
    }
}

/// A `holds` step's check, run in a session: why the step fails, if it does.
pub(crate) async fn check_holds(
    name: &str,
    check: &ProbeCheck,
    session: &mut dyn Session,
) -> Result<(), String> {
    match held(check, session).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(why)) => Err(format!("{name} does not hold: {why}")),
        Err(defect) => Err(format!("{name} asked a query that died: {defect}")),
    }
}

/// Run a check in a session: `Ok` when it holds, or why not; the defect
/// a query it asked died with comes first, whatever the check said.
pub(crate) async fn held(
    check: &ProbeCheck,
    session: &mut dyn Session,
) -> Result<Result<(), Violation>, Defect> {
    let mut probe = Probe::new(session);
    let holds = check(&mut probe).await;
    match probe.died() {
        Some(defect) => Err(defect),
        None => Ok(holds),
    }
}
