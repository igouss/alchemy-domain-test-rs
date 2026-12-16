use crate::Timestamp;
use std::rc::Rc;
use std::sync::Arc;

/// What a committed event carries besides itself: upstream's `Envelope`
/// (Aggregate.ts). An aggregate's `evolve` is given one, as in [the crate's
/// example](crate#examples).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Envelope<'a> {
    /// The instance that committed it.
    pub id: &'a str,
    /// Its stream: `Aggregate/id`.
    pub stream: &'a str,
    /// Its number on the stream, from 1.
    pub seq: u64,
    at: Timestamp,
    /// The id of the command that recorded it.
    pub command_id: &'a str,
    /// The flow it belongs to: a story's command's own id, kept by every
    /// command a reaction to it sends, schedules or starts a saga run for.
    /// History (`given`) and a compaction's roll-up are flows of their own,
    /// named after their command id.
    pub correlation_id: &'a str,
}

impl<'a> Envelope<'a> {
    /// To call `evolve` with outside a model, in a unit test or a prover.
    #[must_use]
    pub fn new(
        id: &'a str,
        stream: &'a str,
        seq: u64,
        at: Timestamp,
        command_id: &'a str,
        correlation_id: &'a str,
    ) -> Self {
        Envelope { id, stream, seq, at, command_id, correlation_id }
    }

    /// When it was committed: the story's clock for history (`given`) too.
    /// In a proof, the time the command is handled at, any time.
    #[must_use]
    pub fn at(&self) -> Timestamp {
        self.at
    }
}

/// An [`Envelope`] that owns what it says: for what outlives the event's
/// delivery, as a policy's trigger does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct EnvelopeBuf {
    id: Arc<str>,
    stream: Rc<str>,
    seq: u64,
    at: Timestamp,
    command_id: Rc<str>,
    correlation_id: Rc<str>,
}

impl EnvelopeBuf {
    #[must_use]
    pub(crate) fn new(
        id: Arc<str>,
        stream: Rc<str>,
        seq: u64,
        at: Timestamp,
        command_id: Rc<str>,
        correlation_id: Rc<str>,
    ) -> Self {
        EnvelopeBuf { id, stream, seq, at, command_id, correlation_id }
    }

    #[must_use]
    pub(crate) fn envelope(&self) -> Envelope<'_> {
        Envelope::new(
            &self.id,
            &self.stream,
            self.seq,
            self.at,
            &self.command_id,
            &self.correlation_id,
        )
    }
}

impl From<&Envelope<'_>> for EnvelopeBuf {
    fn from(envelope: &Envelope<'_>) -> EnvelopeBuf {
        EnvelopeBuf {
            id: envelope.id.into(),
            stream: envelope.stream.into(),
            seq: envelope.seq,
            at: envelope.at,
            command_id: envelope.command_id.into(),
            correlation_id: envelope.correlation_id.into(),
        }
    }
}
