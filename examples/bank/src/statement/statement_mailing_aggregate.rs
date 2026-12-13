use super::{CancelStatement, RequestStatement, SendStatement};
use alchemy_domain_test::{Aggregate, Block, Envelope, Message, Symbolic};

/// What happened to an account's statement.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum StatementEvent {
    /// A statement was asked for.
    #[message(tag = "StatementRequested")]
    Requested,
    /// The statement asked for was sent.
    #[message(tag = "StatementSent")]
    Sent,
    /// The request was cancelled before the statement was sent.
    #[message(tag = "StatementCancelled")]
    Cancelled,
}

/// Where an account's statement is.
#[derive(Clone, Debug, Default, PartialEq, Message, Symbolic)]
pub enum StatementState {
    /// None is asked for: never, or the last request was cancelled.
    #[default]
    None,
    /// A statement is asked for, and waits to be sent.
    Requested,
    /// The last statement asked for was sent.
    Sent,
}

/// An account's statement: asked for, then sent the next day, unless the
/// request is cancelled first.
#[derive(Debug, Block)]
pub struct StatementMailing;

impl Aggregate for StatementMailing {
    type State = StatementState;
    type Event = StatementEvent;
    type Commands = (RequestStatement, SendStatement, CancelStatement);
    fn evolve(_: StatementState, event: &StatementEvent, _: &Envelope<'_>) -> StatementState {
        match event {
            StatementEvent::Requested => StatementState::Requested,
            StatementEvent::Sent => StatementState::Sent,
            StatementEvent::Cancelled => StatementState::None,
        }
    }
}
