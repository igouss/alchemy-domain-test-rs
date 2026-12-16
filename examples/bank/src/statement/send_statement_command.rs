use super::{StatementEvent, StatementMailing, StatementState};
use alchemy_domain_test::{Command, Cx, Handles, Message};
use std::convert::Infallible;

/// Send a requested statement, as `StatementDelivery` schedules it. With none pending, it
/// records nothing.
#[derive(Clone, Debug, PartialEq, Message, Command)]
pub struct SendStatement {
    /// The account whose statement to send.
    pub account_id: String,
}

impl Handles<SendStatement> for StatementMailing {
    fn target(command: &SendStatement) -> String {
        command.account_id.clone()
    }
    fn decide(
        state: &StatementState,
        _: &SendStatement,
        _: &Cx<'_>,
    ) -> Result<Vec<StatementEvent>, Infallible> {
        Ok(match state {
            StatementState::Requested => vec![StatementEvent::Sent],
            StatementState::None | StatementState::Sent => vec![],
        })
    }
}
