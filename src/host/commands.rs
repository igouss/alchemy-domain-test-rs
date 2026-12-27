//! Sending commands through a host (upstream's `client.send`), to an
//! aggregate's instance or a decision: its receipt, or why not.

use crate::Command;
use crate::Defect;
use crate::aggregate::{Receipt, receipt, typed_receipt};
use crate::dynamic::{Key, Val};
use crate::runtime::{Decided, SendMeta, Undecided, lookup_receipt, send};

use super::{Caller, Host, HostError};

/// How a command is sent: under an id of its caller's, and by whom. By
/// default under an id the host derives, by a caller that provides nothing.
/// See [the module's example](crate::host#examples).
#[derive(Debug, Clone, Default)]
pub struct SendOptions {
    command_id: Option<String>,
    caller: Caller,
}

impl SendOptions {
    /// Sent under this id (upstream's `commandId`). Sent again under it, it
    /// answers its first receipt, with its events as they are now; a
    /// different command under it is not applied ([`HostError::CommandIdReused`]).
    #[must_use]
    pub fn id(command_id: impl Into<String>) -> SendOptions {
        SendOptions { command_id: Some(command_id.into()), caller: Caller::default() }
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
    /// decision, under an id the host derives. What it causes runs as the
    /// host [settles](Self::settle).
    ///
    /// # Errors
    /// Its rejection, or why it could not be decided.
    pub fn send<C: Command>(
        &self,
        command: C,
    ) -> Result<Receipt<C::Reply>, HostError<C::Rejection>> {
        self.send_with(command, SendOptions::default())
    }

    /// [`send`](Self::send), with its options: the id it is sent under, and
    /// the services and span of its caller.
    ///
    /// # Errors
    /// As [`send`](Self::send), and [`HostError::CommandIdReused`].
    pub fn send_with<C: Command>(
        &self,
        command: C,
        options: SendOptions,
    ) -> Result<Receipt<C::Reply>, HostError<C::Rejection>> {
        let decided = self.send_keyed(&Key::of::<C>(), Val::new(command), options)?;
        match receipt::<C>(decided) {
            Ok(Ok(receipt)) => Ok(receipt),
            Ok(Err(rejection)) => Err(HostError::Rejected(rejection)),
            Err(defect) => Err(HostError::Defect(defect)),
        }
    }

    /// Read the receipt an earlier accepted `command` answered under
    /// `command_id`, without sending or deciding it (upstream's
    /// `client.receipt`): `Ok(None)` when the instance accepted nothing under
    /// that id, or [`HostError::CommandIdReused`] when another command was
    /// accepted under it.
    ///
    /// # Errors
    /// [`HostError::CommandIdReused`], or why the lookup could not run (a
    /// decision command keeps no receipts).
    pub fn receipt<C: Command>(
        &self,
        command: C,
        command_id: &str,
    ) -> Result<Option<Receipt<C::Reply>>, HostError> {
        self.receipt_with(command, command_id, &Caller::default())
    }

    /// [`receipt`](Self::receipt), by a caller: the span it is made in.
    ///
    /// # Errors
    /// As [`receipt`](Self::receipt).
    pub fn receipt_with<C: Command>(
        &self,
        command: C,
        command_id: &str,
        caller: &Caller,
    ) -> Result<Option<Receipt<C::Reply>>, HostError> {
        self.halted()?;
        let parent = self.parent_of(caller.parent.as_ref());
        let found =
            lookup_receipt(&self.rt, &Key::of::<C>(), &Val::new(command), command_id, parent)
                .map_err(|err| match err {
                    Undecided::Faulted(fault) => HostError::Faulted(fault),
                    Undecided::NotInModel(why) => HostError::NotInModel(why),
                    defect => HostError::Defect(Defect::new(defect.to_string())),
                })?;
        match found {
            Ok(Some(raw)) => typed_receipt::<C>(raw).map(Some).map_err(HostError::Defect),
            Ok(None) => Ok(None),
            Err(reused) => Err(HostError::CommandIdReused(reused)),
        }
    }

    pub(crate) fn send_keyed<R>(
        &self,
        key: &Key,
        command: Val,
        options: SendOptions,
    ) -> Result<Decided, HostError<R>> {
        self.halted()?;
        let SendOptions { command_id, caller } = options;
        let command_id = command_id.unwrap_or_else(|| self.next_id());
        // Every send is told apart by what it sends under its id, a derived
        // one too: a caller that names an id the host derived, with another
        // command, is refused rather than answered the first receipt.
        let meta = SendMeta::new(command_id.as_str(), None, self.parent_of(caller.parent.as_ref()))
            .named();
        let services = self.services_of(&caller);
        match send(&self.rt, key, command, meta, &services) {
            Ok(sent) => sent.map_err(HostError::CommandIdReused),
            Err(Undecided::Faulted(fault)) => Err(HostError::Faulted(fault)),
            Err(Undecided::NotInModel(why)) => Err(HostError::NotInModel(why)),
            Err(defect) => Err(HostError::Defect(Defect::new(defect.to_string()))),
        }
    }
}
