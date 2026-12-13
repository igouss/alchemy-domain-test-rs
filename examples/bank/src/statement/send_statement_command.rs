use super::{StatementEvent, StatementMailing, StatementState};
use alchemy_domain_test::{Command, Cx, Handles, Message, Str, Symbolic};
use std::convert::Infallible;

/// Send a requested statement, as `StatementDelivery` schedules it. With none pending, it
/// records nothing.
#[derive(Clone, Debug, PartialEq, Message, Command, Symbolic)]
pub struct SendStatement {
    /// The account whose statement to send.
    pub account_id: Str,
}

impl Handles<SendStatement> for StatementMailing {
    fn target(command: &SendStatement) -> String {
        command.account_id.to_string()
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
    fn reply(_: &StatementState, _: &SendStatement) {}
}
