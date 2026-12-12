use super::{StatementEvent, StatementMailing, StatementState};
use alchemy_domain_test::prelude::*;

#[derive(Clone, Debug, PartialEq, Message, Symbolic)]
pub struct SendStatement {
    pub account_id: Str,
}

impl Command for SendStatement {
    const NAME: &'static str = "SendStatement";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}

impl Handles<SendStatement> for StatementMailing {
    fn target(command: &SendStatement) -> String {
        command.account_id.to_string()
    }
    fn decide(
        state: &StatementState,
        _: &SendStatement,
        _: &Cx<'_>,
    ) -> Result<Vec<StatementEvent>, Never> {
        Ok(match state {
            StatementState::Requested => vec![StatementEvent::StatementSent],
            StatementState::None | StatementState::Sent => vec![],
        })
    }
    fn reply(_: &StatementState, _: &SendStatement) {}
}
