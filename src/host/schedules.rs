//! Scheduling commands through a host (upstream's `client.schedule` and
//! `client.unschedule`): the same runtime operations a policy's or a
//! saga's [`Effects`](crate::effects::Effects) schedule through.

use crate::aggregate::{Aggregate, Command, Ref};
use crate::dynamic::{Key, StreamRef, Val};
use crate::message::Defect;
use crate::runtime::{Scheduling, Undecided, Unschedulable, schedule, unschedule};

use super::{Caller, Due, Host, ScheduleError, ScheduleReceipt, UnscheduleError};

impl Host {
    /// Send a command later: at a time, or after a while on the clock,
    /// optionally under an id of the caller's ([`Due::id`]). Scheduling
    /// under an id the instance already has replaces that command, pending
    /// or already run. Without one it is scheduled under the id the host
    /// derives for the command. It fires as the host settles once the clock
    /// reaches it.
    ///
    /// # Errors
    /// A decision decides it, or nothing in the model does.
    pub fn schedule<C: Command>(
        &self,
        command: C,
        due: impl Into<Due>,
    ) -> Result<ScheduleReceipt, ScheduleError> {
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
    ) -> Result<ScheduleReceipt, ScheduleError> {
        self.schedule_keyed(
            &Key::of::<C>(),
            C::NAME,
            Val::new(command),
            due.into(),
            caller,
        )
    }

    /// Cancel a pending scheduled command on an instance by the id it was
    /// scheduled under (the one its receipt has). Once this succeeds the
    /// command never runs.
    ///
    /// # Errors
    /// It ran, it was cancelled before, or nothing was scheduled under the
    /// id: each naming the instance and the id.
    pub fn unschedule<A: Aggregate>(
        &self,
        instance: &Ref<A>,
        id: &str,
    ) -> Result<(), UnscheduleError> {
        self.unschedule_with(instance, id, &Caller::default())
    }

    /// [`unschedule`](Self::unschedule), by a caller: the span it is made in.
    ///
    /// # Errors
    /// As [`unschedule`](Self::unschedule).
    pub fn unschedule_with<A: Aggregate>(
        &self,
        instance: &Ref<A>,
        id: &str,
        caller: &Caller,
    ) -> Result<(), UnscheduleError> {
        self.unschedule_at(&instance.stream(), id, caller)
    }

    /// Schedule the command `name`, as the model knows it by `key`.
    pub(super) fn schedule_keyed(
        &self,
        key: &Key,
        name: &str,
        command: Val,
        due: Due,
        caller: &Caller,
    ) -> Result<ScheduleReceipt, ScheduleError> {
        self.halted().map_err(ScheduleError::Faulted)?;
        let command_id = self.next_id();
        let scheduling = Scheduling {
            key,
            name,
            command,
            due,
            correlation_id: command_id.clone(),
            command_id,
            parent: self.parent_of(caller),
            services: &self.services_of(caller),
        };
        schedule(&self.rt, scheduling).map_err(|why| match why {
            Unschedulable::Undecided(Undecided::Faulted(fault)) => ScheduleError::Faulted(fault),
            Unschedulable::Undecided(Undecided::NotInModel(why)) => ScheduleError::NotInModel(why),
            defect => ScheduleError::Defect(Defect::new(defect.to_string())),
        })
    }

    /// Cancel what is scheduled under `id` on the instance on `stream`.
    pub(super) fn unschedule_at(
        &self,
        stream: &StreamRef,
        id: &str,
        caller: &Caller,
    ) -> Result<(), UnscheduleError> {
        unschedule(&self.rt, stream, id, self.parent_of(caller))
    }
}
