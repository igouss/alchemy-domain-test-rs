//! The commands a policy or a saga sends and schedules.

use crate::aggregate::CommandIdReused;
use crate::dynamic::{Key, StreamRef, Val};
use crate::effects::{Due, ScheduleReceipt, UnscheduleError};
use crate::runtime::{Decided, Scheduling, schedule, send, unschedule};

use super::{Effects, die};

impl Effects {
    /// Send the command `name`, as the model knows it by `key`, to what
    /// decides it, under an id derived for it: in a saga, a step of its own.
    /// One nothing decides ends the task with a defect.
    pub(crate) async fn send_keyed(&self, key: &Key, name: &str, command: Val) -> Decided {
        self.step(|| name.to_string()).await;
        let meta = self.meta(&self.next_id());
        match send(&self.rt, key, name, command, meta, &self.services) {
            Ok(Ok(decided)) => decided,
            Ok(Err(reused)) => die(&self.rt, reused.to_string()).await,
            Err(problem) => die(&self.rt, problem.to_string()).await,
        }
    }

    /// The same, under `command_id`, an id of the caller's: what was sent
    /// under it tells it apart from another command (upstream fingerprints
    /// only an id its caller names). Sent again under it, it is answered its
    /// first receipt, and decided no more.
    ///
    /// # Errors
    /// Another command was sent under the id (upstream's `CommandIdReused`):
    /// this one is not applied.
    pub(crate) async fn send_keyed_as(
        &self,
        key: &Key,
        name: &str,
        command: Val,
        command_id: &str,
    ) -> Result<Decided, CommandIdReused> {
        self.step(|| name.to_string()).await;
        let meta = self.meta(command_id).named(&command);
        match send(&self.rt, key, name, command, meta, &self.services) {
            Ok(sent) => sent,
            Err(problem) => die(&self.rt, problem.to_string()).await,
        }
    }

    /// Schedule the command `name`, as the model knows it by `key`: see the
    /// typed `schedule`. Only an aggregate's command is scheduled.
    pub(crate) async fn schedule_keyed(
        &self,
        key: &Key,
        name: &str,
        command: Val,
        due: Due,
    ) -> ScheduleReceipt {
        let command_id = self.next_id();
        let scheduling = Scheduling {
            key,
            name,
            command,
            due,
            correlation_id: self.correlation(&command_id).to_string(),
            command_id,
            parent: self.parent().cloned(),
            services: &self.services,
        };
        match schedule(&self.rt, scheduling) {
            Ok(receipt) => receipt,
            Err(problem) => die(&self.rt, problem.to_string()).await,
        }
    }

    /// Cancel a pending scheduled command on an instance's stream by the id
    /// it was scheduled under: see the typed `unschedule`.
    pub(crate) fn unschedule_at(
        &self,
        stream: &StreamRef,
        id: &str,
    ) -> Result<(), UnscheduleError> {
        unschedule(&self.rt, stream, id, self.parent().cloned())
    }
}
