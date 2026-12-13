use super::Decision;
use crate::Command;
use crate::aggregate::RepliedCommand;

/// A decision's reply to its command, when the command declares one (`#[command(reply = ..)]`):
/// a decision whose command has none needs none. See [the module's example](crate::decision#examples).
#[diagnostic::on_unimplemented(
    message = "`{Self}` gives no reply to its command",
    note = "its command declares a reply: `{Self}` gives it in `impl DecisionReplies for {Self}`"
)]
pub trait DecisionReplies: Decision
where
    Self::Command: RepliedCommand,
{
    /// The reply, from each instance as it is after the events.
    fn reply(after: &Self::Reads, command: &Self::Command) -> <Self::Command as Command>::Reply;
}

pub(crate) use given::RepliedBy;

mod given {
    use super::DecisionReplies;
    use crate::Command;
    use crate::aggregate::{NoReply, Replied, RepliedCommand};
    use crate::decision::Decision;

    pub trait ReplyAcross<D: Decision + ?Sized, C: Command> {
        fn reply(after: &D::Reads, command: &C) -> C::Reply;
    }

    impl<D: Decision + ?Sized, C: Command<Reply = ()>> ReplyAcross<D, C> for NoReply {
        fn reply(_: &D::Reads, _: &C) {}
    }

    impl<D: DecisionReplies<Command = C>, C: RepliedCommand> ReplyAcross<D, C> for Replied {
        fn reply(after: &D::Reads, command: &C) -> C::Reply {
            D::reply(after, command)
        }
    }

    pub trait RepliedBy<D: Decision + ?Sized>: Command {
        fn reply(after: &D::Reads, command: &Self) -> Self::Reply;
    }

    impl<D: Decision + ?Sized, C: Command> RepliedBy<D> for C
    where
        C::Replying: ReplyAcross<D, C>,
    {
        fn reply(after: &D::Reads, command: &C) -> C::Reply {
            <C::Replying as ReplyAcross<D, C>>::reply(after, command)
        }
    }
}
