//! An event-sourced model as a driver: each session a fresh [`Host`].

use crate::dynamic::Val;
use crate::host::{Caller, Host, HostBuilder, QueryError, SendError, SendOptions};
use crate::message::{Defect, Exit};
use crate::model::{Model, Services};
use crate::query::PageOptions;
use crate::time::Timestamp;
use std::future::ready;
use std::rc::Rc;
use std::time::Duration;

use super::{CommandRef, Driver, DriverFuture, QueryRef};

/// A [`Model`] as a [`Driver`]: any event-sourced model is a system a
/// [`Spec`](crate::spec::Spec) runs against, as it is.
///
/// Each session is a fresh [`Host`]. A command is sent to what decides it,
/// by its type (or, for a model defined at run time, its tag), by a
/// [`Caller`] that provides the spec's services; then the host settles,
/// so the policies, sagas and scheduled commands it set off have run
/// before the reply is observed. Setting or moving the clock settles too,
/// so what falls due runs. A query is asked as such a caller.
///
/// How each ends, as the host says:
///
/// - accepted: `Exit::Success` with the reply; rejected: `Exit::Failure`
///   with the rejection (a query's refusal of the caller too);
/// - a defect (nothing in the model decides the command, the model has no
///   such query, its handler died) or a host callback's fault: `Exit::Die`;
/// - settling after it failed: the host did not settle, or what the step
///   set off failed (a policy's reaction, a scheduled command or a
///   projection's handler died; a saga run died), which fails a story too:
///   `Exit::Die`, saying what failed;
/// - the clock set earlier than it is: the step fails, as a story's does.
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::host::Host;
/// # use bank_domain::*;
/// let bank = HostDriver::with(|| {
///     Host::builder(bank()).adapter::<Score, _, _>(|_| async { Ok(Scored { risk: 0.into() }) })
/// });
/// Spec::new()
///     .when(DepositMoney { account_id: "a-1".into(), amount: 100.into() })
///     .replied(Balance { balance: 100.into() })
///     .check_on(&bank);
/// ```
#[derive(Clone)]
pub struct HostDriver {
    make: Rc<dyn Fn() -> HostBuilder>,
}

impl std::fmt::Debug for HostDriver {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HostDriver").finish_non_exhaustive()
    }
}

impl HostDriver {
    /// A driver of `model`, each session a host built as
    /// [`Host::builder`] builds it: no adapter, so a call to an external
    /// operation dies (use [`with`](Self::with) to give it adapters).
    #[must_use]
    pub fn new(model: Model) -> HostDriver {
        HostDriver::with(move || Host::builder(model.clone()))
    }

    /// A driver whose each session is the host `make` declares: with the
    /// adapters of the external operations its policies and sagas call,
    /// the services every caller is given, the time its clock starts at
    /// (2026-01-01T00:00:00Z unless it says: a spec's `clock` step cannot
    /// set it earlier), its invariants enforced.
    pub fn with(make: impl Fn() -> HostBuilder + 'static) -> HostDriver {
        HostDriver {
            make: Rc::new(make),
        }
    }
}

impl Driver for HostDriver {
    type Session = Host;

    fn start(&self) -> DriverFuture<'_, Result<Host, Defect>> {
        let built = (self.make)().build();
        Box::pin(ready(built.map_err(|error| Defect::new(error.to_string()))))
    }

    fn send<'a>(
        &'a self,
        host: &'a mut Host,
        command: &'a CommandRef,
        value: &'a Val,
        services: &'a Services,
    ) -> DriverFuture<'a, Exit<Val, Val>> {
        Box::pin(async move {
            let kept = Kept::of(host);
            let options = SendOptions {
                command_id: None,
                caller: caller_of(services),
            };
            let exit = match host.send_keyed(&command.key, &command.name, value.clone(), options) {
                Ok(Ok(receipt)) => Exit::Success(receipt.reply),
                Ok(Err(rejection)) => Exit::Failure(rejection),
                Err(SendError::CommandIdReused(reused)) => Exit::Failure(Val::new(reused)),
                Err(SendError::NotInModel(why)) => return Exit::Die(Defect::new(why.to_string())),
                Err(SendError::Defect(defect)) => return Exit::Die(defect),
                Err(SendError::Faulted(fault)) => return Exit::Die(fault.defect()),
                Err(SendError::Rejected(never)) => match never {},
            };
            match settle(host, kept).await {
                Ok(()) => exit,
                Err(defect) => Exit::Die(defect),
            }
        })
    }

    fn query<'a>(
        &'a self,
        host: &'a mut Host,
        query: &'a QueryRef,
        input: &'a Val,
        page: &'a PageOptions,
        services: &'a Services,
    ) -> DriverFuture<'a, Exit<Val, Val>> {
        let asked = host.ask_keyed(&query.key, &query.name, input, page, &caller_of(services));
        Box::pin(ready(match asked {
            Ok(answer) => Exit::Success(answer),
            Err(QueryError::Rejected(rejection)) => Exit::Failure(rejection),
            Err(QueryError::NotInModel(why)) => Exit::Die(Defect::new(why.to_string())),
            Err(QueryError::Defect(defect)) => Exit::Die(defect),
            Err(QueryError::Faulted(fault)) => Exit::Die(fault.defect()),
        }))
    }

    fn set_clock<'a>(
        &'a self,
        host: &'a mut Host,
        at: Timestamp,
    ) -> DriverFuture<'a, Result<(), Defect>> {
        Box::pin(async move {
            let kept = Kept::of(host);
            host.set_clock(at)
                .map_err(|moved_back| Defect::new(moved_back.to_string()))?;
            settle(host, kept).await
        })
    }

    fn advance<'a>(
        &'a self,
        host: &'a mut Host,
        by: Duration,
    ) -> DriverFuture<'a, Result<(), Defect>> {
        Box::pin(async move {
            let kept = Kept::of(host);
            host.advance(by);
            settle(host, kept).await
        })
    }
}

/// Who a spec's step calls the host as: a caller that provides the spec's services.
fn caller_of(services: &Services) -> Caller {
    Caller {
        services: services.clone(),
        parent: None,
    }
}

/// How many failures and saga deaths the host kept before a step.
struct Kept {
    failures: usize,
    deaths: usize,
}

impl Kept {
    fn of(host: &Host) -> Kept {
        Kept {
            failures: host.failures().len(),
            deaths: host.deaths().len(),
        }
    }
}

/// Run what a step set off until the host is idle: the defect, when it did
/// not settle, or when what ran since `kept` failed.
async fn settle(host: &Host, kept: Kept) -> Result<(), Defect> {
    host.settle()
        .await
        .map_err(|error| Defect::new(error.to_string()))?;
    if let Some(failure) = host.failures().get(kept.failures) {
        return Err(Defect::new(format!("what it set off failed: {failure}")));
    }
    if let Some(death) = host.deaths().get(kept.deaths) {
        return Err(Defect::new(format!(
            "what it set off failed: saga {} run {} died with {}",
            death.saga, death.key, death.defect
        )));
    }
    Ok(())
}
