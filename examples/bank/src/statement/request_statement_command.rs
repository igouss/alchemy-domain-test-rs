use super::{StatementEvent, StatementMailing, StatementState};
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message, Command, Symbolic)]
#[command(rejection = AlreadyPending)]
pub struct RequestStatement {
    pub account_id: Str,
}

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
            StatementState::None | StatementState::Sent => {
                Ok(vec![StatementEvent::StatementRequested])
            }
        }
    }
    fn reply(_: &StatementState, _: &RequestStatement) {}
}
