use super::{StatementEvent, StatementMailing, StatementState};
use alchemy_domain_test::{Command, Cx, Handles, Message, Str, Symbolic};
use std::convert::Infallible;

/// Withdraw a statement request before it is sent. With none pending, it records nothing.
#[derive(Clone, Debug, PartialEq, Message, Command, Symbolic)]
pub struct CancelStatement {
    /// The account whose statement request to cancel.
    pub account_id: Str,
}

impl Handles<CancelStatement> for StatementMailing {
    fn target(command: &CancelStatement) -> String {
        command.account_id.to_string()
    }
    fn decide(
        state: &StatementState,
        _: &CancelStatement,
        _: &Cx<'_>,
    ) -> Result<Vec<StatementEvent>, Infallible> {
        Ok(match state {
            StatementState::Requested => vec![StatementEvent::Cancelled],
            StatementState::None | StatementState::Sent => vec![],
        })
    }
    fn reply(_: &StatementState, _: &CancelStatement) {}
}
