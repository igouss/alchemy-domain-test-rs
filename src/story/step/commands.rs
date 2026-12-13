//! What the steps about commands hold: the command a `when` sends, and how
//! a `given` commits its events.

use crate::Command;
use crate::aggregate::CommandIdReused;
use crate::block::StreamRef;
use crate::dynamic::{Key, Unstorable, Val};
use crate::model::Services;
use crate::runtime::{Run, SendMeta, Shared, Undecided, send};
use crate::story::{Dialect, ExpectedEvents};

use super::clip;
use std::fmt::Debug;

/// The command a `when` is about to send, as [`Story::provide_with`](crate::Story::provide_with) sees it.
/// See [the context module's example](crate::context#examples).
#[derive(Debug, Clone, Copy)]
pub struct Sent<'a> {
    /// The command's name: its type's, or a dynamic command's tag.
    pub command: &'a str,
    /// The streams the command is for: its instance's, or each one its
    /// decision reads, in the order the decision names them.
    pub targets: &'a [StreamRef],
    pub(in crate::story) payload: &'a Val,
}

#[derive(Clone)]
pub(crate) enum Outcome {
    /// With the reply.
    Accepted(Val),
    /// With the rejection.
    Rejected(Val),
}

/// A command as a step or an action sends it: what the model knows it by,
/// and its value. Its `Debug` form is the value's.
#[derive(Clone)]
pub(crate) struct Sending {
    pub key: Key,
    pub command: Val,
}

impl Sending {
    pub(crate) fn of<C: Command>(command: C) -> Sending {
        Sending { key: Key::of::<C>(C::NAME), command: Val::new(command) }
    }

    /// Send it to what decides it, under an id, with the services given:
    /// how it ended, or why it could not be decided. What it sends under
    /// the id tells it apart from another command, as upstream's story
    /// names the id of every command it sends.
    pub(crate) fn send(
        &self,
        rt: &Shared,
        command_id: &str,
        services: &Services,
    ) -> Result<Result<Outcome, CommandIdReused>, Undecided> {
        // A story's command starts a flow, named after it, and a trace
        // (or continues the span the story runs in).
        let story_span = rt.setup.telemetry.story_span().cloned();
        let decided = send(
            rt,
            &self.key,
            self.command.clone(),
            SendMeta::new(command_id, None, story_span).named(&self.command),
            services,
        )?;
        Ok(decided.map(|decided| match decided {
            Ok(receipt) => Outcome::Accepted(receipt.reply),
            Err(rejection) => Outcome::Rejected(rejection),
        }))
    }
}

impl Debug for Sending {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        Debug::fmt(&self.command, f)
    }
}

/// Commits a `given` step's events on the instance of the model's aggregate
/// at the place given: how many events it holds after, or the event it does not store, when it
/// committed none.
pub(in crate::story) type CommitGiven = dyn Fn(&Run, usize) -> Result<usize, Unstorable>;

pub(in crate::story) fn shown_events(dialect: &dyn Dialect, events: &ExpectedEvents) -> String {
    if events.is_nothing() { "nothing new".to_string() } else { clip(&events.brief(dialect), 80) }
}
