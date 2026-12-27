use crate::aggregate::CommandIdReused;
use crate::block::StreamRef;
use crate::dynamic::{Key, Val};
use crate::effects::{Due, ScheduleReceipt, UnscheduleError};
use crate::runtime::{Decided, Scheduling, lookup_receipt, schedule, send, unschedule};

use super::{EffectsOwner, die};
use crate::Effects;

impl Effects {
    /// Send the command the model knows by `key` to what decides it, under
    /// an id derived for it: in a saga, a step of its own. One nothing
    /// decides ends the task with a defect.
    pub(crate) async fn send_keyed(&self, key: &Key, command: Val) -> Decided {
        self.step(|| key.to_string()).await;
        let meta = self.meta(self.next_id());
        match send(&self.rt, key, command, meta, &self.services) {
            Ok(Ok(decided)) => self.decided(decided),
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
        command: Val,
        command_id: &str,
    ) -> Result<Decided, CommandIdReused> {
        self.step(|| key.to_string()).await;
        let meta = self.meta(command_id).named();
        match send(&self.rt, key, command, meta, &self.services) {
            Ok(sent) => sent.map(|decided| self.decided(decided)),
            Err(problem) => die(&self.rt, problem.to_string()).await,
        }
    }

    pub(crate) async fn receipt_keyed(
        &self,
        key: &Key,
        command: &Val,
        command_id: &str,
    ) -> Result<Option<crate::aggregate::Receipt<Val>>, CommandIdReused> {
        match lookup_receipt(&self.rt, key, command, command_id, self.parent().cloned()) {
            Ok(found) => found,
            Err(problem) => die(&self.rt, problem.to_string()).await,
        }
    }

    /// A command it sent, decided: a policy's delivery that had one refused may go otherwise
    /// when it comes again.
    fn decided(&self, decided: Decided) -> Decided {
        if decided.is_err()
            && let EffectsOwner::Policy { handling: Some(handling) } = &self.owner
        {
            handling.refused();
        }
        decided
    }

    /// Schedule the command the model knows by `key`: see the typed
    /// `schedule`. Only an aggregate's command is scheduled.
    pub(crate) async fn schedule_keyed(
        &self,
        key: &Key,
        command: Val,
        due: Due,
    ) -> ScheduleReceipt {
        let command_id = self.next_id();
        let scheduling = Scheduling {
            key,
            command,
            due,
            correlation_id: self.correlation(&command_id),
            command_id,
            parent: self.parent().cloned(),
            services: &self.services,
        };
        match schedule(&self.rt, scheduling) {
            Ok(receipt) => receipt,
            Err(problem) => die(&self.rt, problem.to_string()).await,
        }
    }

    /// Cancel a pending scheduled command on an aggregate instance by the
    /// id it was scheduled under (see [`Effects::unschedule`]).
    ///
    /// # Errors
    /// Why there was nothing to cancel.
    pub(crate) fn unschedule_on(
        &self,
        stream: &StreamRef,
        id: &str,
    ) -> Result<(), UnscheduleError> {
        unschedule(&self.rt, stream, id, self.parent().cloned())
    }
}
