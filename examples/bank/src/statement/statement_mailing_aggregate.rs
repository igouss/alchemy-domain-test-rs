use super::{CancelStatement, RequestStatement, SendStatement};
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum StatementEvent {
    StatementRequested,
    StatementSent,
    StatementCancelled,
}

#[derive(Clone, Debug, Default, PartialEq, Message, Symbolic)]
pub enum StatementState {
    #[default]
    None,
    Requested,
    Sent,
}

/// An account's statement: asked for, then sent the next day, unless the
/// request is cancelled first.
#[derive(Debug)]
pub struct StatementMailing;

impl Aggregate for StatementMailing {
    const NAME: &'static str = "StatementMailing";
    type State = StatementState;
    type Event = StatementEvent;
    type Commands = (RequestStatement, SendStatement, CancelStatement);
    fn evolve(_: StatementState, event: &StatementEvent, _: &Envelope<'_>) -> StatementState {
        match event {
            StatementEvent::StatementRequested => StatementState::Requested,
            StatementEvent::StatementSent => StatementState::Sent,
            StatementEvent::StatementCancelled => StatementState::None,
        }
    }
}
