//! Sending commands through a host (upstream's `client.send`), to an
//! aggregate's instance or a decision: its receipt, or why not.

use crate::aggregate::{Command, CommandIdReused, Receipt, receipt};
use crate::dynamic::{Fault, Key, Val};
use crate::message::Defect;
use crate::runtime::{Decided, SendMeta, Undecided, send};

use super::{Caller, Host, SendError};

/// How a command is sent: under an id of its caller's, and by whom.
#[derive(Clone, Default)]
pub struct SendOptions {
    /// The id it is sent under (upstream's `commandId`). Sent again under
    /// it, it answers its first receipt, with its events as they are now; a
    /// different command under it is not applied
    /// ([`SendError::CommandIdReused`]). `None`: one the host derives.
    pub command_id: Option<String>,
    pub caller: Caller,
}

impl SendOptions {
    /// Sent under this id.
    #[must_use]
    pub fn id(command_id: impl Into<String>) -> SendOptions {
        SendOptions {
            command_id: Some(command_id.into()),
            caller: Caller::default(),
        }
    }

    /// Sent by this caller.
    #[must_use]
    pub fn by(mut self, caller: Caller) -> SendOptions {
        self.caller = caller;
        self
    }
}

impl Host {
    /// Send a command to what decides it, an aggregate's instance or a
    /// decision, under an id the host derives: its receipt. What it causes
    /// runs as the host [settles](Self::settle).
    ///
    /// # Errors
    /// Its rejection, or why it could not be decided.
    pub fn send<C: Command>(
        &self,
        command: C,
    ) -> Result<Receipt<C::Reply>, SendError<C::Rejection>> {
        self.send_with(command, SendOptions::default())
    }

    /// [`send`](Self::send), with its options: the id it is sent under, and
    /// the services and span of its caller.
    ///
    /// # Errors
    /// As [`send`](Self::send), and [`SendError::CommandIdReused`].
    pub fn send_with<C: Command>(
        &self,
        command: C,
        options: SendOptions,
    ) -> Result<Receipt<C::Reply>, SendError<C::Rejection>> {
        let decided = self
            .send_keyed(&Key::of::<C>(), C::NAME, Val::new(command), options)
            .map_err(Unsent::into_error)?;
        match receipt::<C>(decided) {
            Ok(Ok(receipt)) => Ok(receipt),
            Ok(Err(rejection)) => Err(SendError::Rejected(rejection)),
            Err(problem) => Err(SendError::Defect(Defect::new(problem))),
        }
    }

    /// Send the command `name`, as the model knows it by `key`: how it was
    /// decided, or why it was not.
    pub(crate) fn send_keyed(
        &self,
        key: &Key,
        name: &str,
        command: Val,
        options: SendOptions,
    ) -> Result<Decided, Unsent> {
        self.halted().map_err(Unsent::Faulted)?;
        let SendOptions { command_id, caller } = options;
        let command_id = command_id.unwrap_or_else(|| self.next_id());
        // Every send is told apart by what it sends under its id, a derived
        // one too: a caller that names an id the host derived, with another
        // command, is refused rather than answered the first receipt.
        let meta = SendMeta::new(&command_id, None, self.parent_of(&caller)).named(&command);
        let services = self.services_of(&caller);
        send(self.shared(), key, name, command, meta, &services).map_err(
            |undecided| match undecided {
                Undecided::Reused(reused) => Unsent::Reused(reused),
                Undecided::Faulted(fault) => Unsent::Faulted(fault),
                defect => Unsent::Defect(Defect::new(defect.to_string())),
            },
        )
    }
}

/// Why a command was not decided: a [`SendError`] but its rejection.
pub(crate) enum Unsent {
    Reused(CommandIdReused),
    Defect(Defect),
    Faulted(Fault),
}

impl Unsent {
    /// As a send of a command whose rejections are `R`s fails.
    pub(super) fn into_error<R>(self) -> SendError<R> {
        match self {
            Unsent::Reused(reused) => SendError::CommandIdReused(reused),
            Unsent::Defect(defect) => SendError::Defect(defect),
            Unsent::Faulted(fault) => SendError::Faulted(fault),
        }
    }
}
