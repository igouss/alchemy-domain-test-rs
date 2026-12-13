use super::{StatementEvent, StatementMailing, StatementState};
use alchemy_domain_test::{Command, Cx, Handles, Message, Str, Symbolic};

/// Ask for an account's statement, which `StatementDelivery` sends the next day.
#[derive(Clone, Debug, PartialEq, Message, Command, Symbolic)]
#[command(rejection = AlreadyPending)]
pub struct RequestStatement {
    /// The account whose statement to send.
    pub account_id: Str,
}

/// A statement of the account is already asked for, and not yet sent.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct AlreadyPending;

impl Handles<RequestStatement> for StatementMailing {
    fn target(command: &RequestStatement) -> String {
        command.account_id.to_string()
    }
    fn decide(
        state: &StatementState,
        _: &RequestStatement,
        _: &Cx<'_>,
    ) -> Result<Vec<StatementEvent>, AlreadyPending> {
        match state {
            StatementState::Requested => Err(AlreadyPending),
            StatementState::None | StatementState::Sent => Ok(vec![StatementEvent::Requested]),
        }
    }
    fn reply(_: &StatementState, _: &RequestStatement) {}
}
