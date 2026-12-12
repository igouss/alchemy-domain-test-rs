use super::{StatementEvent, StatementMailing, StatementState};
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct CancelStatement {
    pub account_id: Str,
}

impl Command for CancelStatement {
    const NAME: &'static str = "CancelStatement";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}

impl Handles<CancelStatement> for StatementMailing {
    fn target(command: &CancelStatement) -> String {
        command.account_id.to_string()
    }
    fn decide(
        state: &StatementState,
        _: &CancelStatement,
        _: &Cx<'_>,
    ) -> Result<Vec<StatementEvent>, Never> {
        Ok(match state {
            StatementState::Requested => vec![StatementEvent::StatementCancelled],
            StatementState::None | StatementState::Sent => vec![],
        })
    }
    fn reply(_: &StatementState, _: &CancelStatement) {}
}
