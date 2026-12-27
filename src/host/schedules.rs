//! Scheduling commands through a host (upstream's `client.schedule` and
//! `client.unschedule`): the same runtime operations a policy's or a
//! saga's [`Effects`](crate::Effects) schedule through.

use crate::Defect;
use crate::aggregate::{Ref, SchedulableCommand};
use crate::block::StreamRef;
use crate::dynamic::{Key, Val};
use crate::effects::UnscheduleError;
use crate::runtime::{Scheduling, Undecided, Unschedulable, schedule, unschedule};
use crate::{Aggregate, Command};
use std::borrow::Borrow;

use super::{Caller, Host, HostError};
use crate::effects::{Due, ScheduleReceipt};

impl Host {
    /// Send a command later: at a time, or after a while on the clock,
    /// optionally under an id of the caller's ([`Due::id`]). Scheduling
    /// under an id the instance already has replaces that command, pending
    /// or already run. Without one it is scheduled under the id the host
    /// derives for the command. It fires as the host settles once the clock
    /// reaches it.
    ///
    /// A command that declares a request context cannot be scheduled without a
    /// [`Caller`]: use [`schedule_with`](Self::schedule_with) to supply one.
    ///
    /// ```compile_fail,E0277
    /// # use alchemy_domain_test::prelude::*;
    /// # use alchemy_domain_test::host::Host;
    /// # use bank_domain::{DepositMoney, bank};
    /// # use std::time::Duration;
    /// # #[story]
    /// fn main() {
    ///     let host = Host::builder(bank().unwrap()).build().unwrap();
    ///     let _ = host.schedule(DepositMoney { account_id: "a-1", amount: 10 }, Duration::from_secs(1));
    /// }
    /// ```
    ///
    /// # Errors
    /// A decision decides it, or nothing in the model does.
    pub fn schedule<C: SchedulableCommand>(
        &self,
        command: C,
        due: impl Into<Due>,
    ) -> Result<ScheduleReceipt, HostError> {
        self.schedule_with(command, due, &Caller::default())
    }

    /// [`schedule`](Self::schedule), by a caller: the services the command
    /// is given when it fires, and the span it is scheduled in.
    ///
    /// # Errors
    /// As [`schedule`](Self::schedule).
    pub fn schedule_with<C: Command>(
        &self,
        command: C,
        due: impl Into<Due>,
        caller: &Caller,
    ) -> Result<ScheduleReceipt, HostError> {
        self.schedule_keyed(&Key::of::<C>(), Val::new(command), due.into(), caller)
    }

    /// Cancel a pending scheduled command on an instance by the id it was
    /// scheduled under (the one its receipt has). Once this succeeds the
    /// command never runs.
    ///
    /// # Errors
    /// [`HostError::Unscheduled`]: it ran, it was cancelled before, or
    /// nothing was scheduled under the id.
    pub fn unschedule<A: Aggregate>(
        &self,
        instance: impl Borrow<Ref<A>>,
        id: &str,
    ) -> Result<(), HostError> {
        self.unschedule_with(instance, id, &Caller::default())
    }

    /// [`unschedule`](Self::unschedule), by a caller: the span it is made in.
    ///
    /// # Errors
    /// As [`unschedule`](Self::unschedule).
    pub fn unschedule_with<A: Aggregate>(
        &self,
        instance: impl Borrow<Ref<A>>,
        id: &str,
        caller: &Caller,
    ) -> Result<(), HostError> {
        self.unschedule_on(&instance.borrow().stream(), id, caller).map_err(HostError::Unscheduled)
    }

    pub(super) fn schedule_keyed(
        &self,
        key: &Key,
        command: Val,
        due: Due,
        caller: &Caller,
    ) -> Result<ScheduleReceipt, HostError> {
        self.halted()?;
        let command_id = self.next_id();
        let scheduling = Scheduling {
            key,
            command,
            due,
            correlation_id: command_id.as_str().into(),
            command_id,
            parent: self.parent_of(caller.parent.as_ref()),
            services: &self.services_of(caller),
        };
        schedule(&self.rt, scheduling).map_err(|why| match why {
            Unschedulable::Undecided(Undecided::Faulted(fault)) => HostError::Faulted(fault),
            Unschedulable::Undecided(Undecided::NotInModel(why)) => HostError::NotInModel(why),
            defect => HostError::Defect(Defect::new(defect.to_string())),
        })
    }

    /// Cancel a pending scheduled command on an instance, by a caller: see
    /// [`unschedule_with`](Self::unschedule_with).
    ///
    /// # Errors
    /// Why there was nothing to cancel.
    pub(crate) fn unschedule_on(
        &self,
        stream: &StreamRef,
        id: &str,
        caller: &Caller,
    ) -> Result<(), UnscheduleError> {
        unschedule(&self.rt, stream, id, self.parent_of(caller.parent.as_ref()))
    }
}
