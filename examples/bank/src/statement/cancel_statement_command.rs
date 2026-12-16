use super::{StatementEvent, StatementMailing, StatementState};
use alchemy_domain_test::{Command, Cx, Handles, Message};
use std::convert::Infallible;

/// Withdraw a statement request before it is sent. With none pending, it records nothing.
#[derive(Clone, Debug, PartialEq, Message, Command)]
pub struct CancelStatement {
    /// The account whose statement request to cancel.
    pub account_id: String,
}

impl Handles<CancelStatement> for StatementMailing {
    fn target(command: &CancelStatement) -> String {
        command.account_id.clone()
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
}
