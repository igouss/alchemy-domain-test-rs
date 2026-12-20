//! Decisions: a command decided against several aggregate instances at once.

use super::declared::Declares;
use super::{Fault, Key, StepVal, TransitionSpec, Val};
use crate::Cx;
use crate::block::{Name, StreamRef};
use crate::context::ContextKey;
use crate::model::Written;
use std::any::TypeId;
use std::rc::Rc;

/// The instances a command involves, one per read, by aggregate and id; one
/// instance may be read more than once.
pub(crate) type ReadsOf = Rc<dyn Fn(&Val) -> Result<Vec<(Name, String)>, Fault>>;
/// Decide a command against every instance read: record events on them, or refuse it.
pub(crate) type DecideAcross =
    Rc<dyn Fn(&mut ReadsVal, &Val, &Cx<'_>) -> Result<Result<(), Val>, Fault>>;
/// The reply, from each read as it is after the events, and the events the
/// decision recorded, in the order it recorded them.
pub(crate) type ReplyAcross = Rc<dyn Fn(&[SlotVal], &[Val], &Val) -> Result<Val, Fault>>;
/// One instance a decision read, as it was read (in a reply, as it is
/// after the events).
#[derive(Clone, Debug)]
pub(crate) struct SlotVal {
    pub(crate) stream: StreamRef,
    pub(crate) state: Val,
    pub(crate) version: u64,
}

impl SlotVal {
    #[must_use]
    pub(crate) fn stream(&self) -> &StreamRef {
        &self.stream
    }

    /// Its state: the initial state for one that has never committed.
    #[must_use]
    pub(crate) fn state(&self) -> &Val {
        &self.state
    }

    /// How many events it ever recorded.
    #[must_use]
    pub(crate) fn version(&self) -> u64 {
        self.version
    }
}

/// What a decision recorded while deciding: either every event it recorded on
/// instances it read, or the first non-recorded item it returned together with
/// the events recorded before it.
#[derive(Debug)]
pub(crate) enum RecordedOutcome {
    Events(Vec<(usize, Val)>),
    Stray { before: Vec<(usize, Val)>, returned: String },
}

/// What a decision decides over: every instance it read, one per read, and
/// what it records on them. It can record only on a read: an instance it
/// did not read has no place here.
#[derive(Debug)]
pub(crate) struct ReadsVal {
    pub(crate) reads: Vec<SlotVal>,
    pub(crate) events: Vec<(usize, Val)>,
    pub(crate) stray: Option<String>,
}

impl ReadsVal {
    pub(crate) fn new(reads: Vec<SlotVal>) -> ReadsVal {
        ReadsVal { reads, events: Vec::new(), stray: None }
    }

    /// Each read, in the order the decision named them.
    #[must_use]
    pub(crate) fn reads(&self) -> &[SlotVal] {
        &self.reads
    }

    pub(crate) fn extend(&mut self, recorded: impl IntoIterator<Item = (usize, Val)>) {
        if self.stray.is_none() {
            self.events.extend(recorded);
        }
    }

    pub(crate) fn into_outcome(self) -> RecordedOutcome {
        match self.stray {
            Some(returned) => RecordedOutcome::Stray { before: self.events, returned },
            None => RecordedOutcome::Events(self.events),
        }
    }
}

/// A decision. Every event it records commits, or none does. It is named
/// after its command, as upstream's is, and found by it, never by its own
/// type.
#[derive(Clone)]
pub(crate) struct DecisionSpec {
    pub(crate) command: Name,
    pub(crate) command_ty: Option<TypeId>,
    /// Every aggregate it may read.
    pub(crate) aggregates: Vec<Key>,
    pub(crate) reads: ReadsOf,
    pub(crate) decide: DecideAcross,
    pub(crate) reply: ReplyAcross,
    pub(crate) declares: Declares,
    pub(crate) transitions: Vec<TransitionSpec<[SlotVal]>>,
}

impl std::fmt::Debug for DecisionSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DecisionSpec")
            .field("command", &self.command)
            .field("aggregates", &self.aggregates)
            .finish_non_exhaustive()
    }
}

impl DecisionSpec {
    pub(crate) fn new(
        command: impl Into<Name>,
        reads: impl Fn(&Val) -> Result<Vec<(Name, String)>, Fault> + 'static,
        decide: impl Fn(&mut ReadsVal, &Val, &Cx<'_>) -> Result<Result<(), Val>, Fault> + 'static,
        reply: impl Fn(&[SlotVal], &[Val], &Val) -> Result<Val, Fault> + 'static,
    ) -> DecisionSpec {
        DecisionSpec {
            command: command.into(),
            command_ty: None,
            aggregates: Vec::new(),
            reads: Rc::new(reads),
            decide: Rc::new(decide),
            reply: Rc::new(reply),
            declares: Declares::default(),
            transitions: Vec::new(),
        }
    }

    /// A rule every step it takes keeps, about the instances together (upstream's
    /// decision `transitions`): that a transfer takes from one account what it
    /// gives the other. As upstream's, nothing holds
    /// a command to it as it is decided: `Verify` holds every step that
    /// records an event to it, and reports a step that breaks it as
    /// `Decision.Rule`. A rule that cannot be read (its `Fault`) halts the run.
    #[must_use]
    pub(crate) fn transition(
        mut self,
        name: impl Into<Name>,
        holds: Written<impl Fn(&StepVal<'_, [SlotVal]>) -> Result<bool, Fault> + 'static>,
    ) -> DecisionSpec {
        self.transitions.push(TransitionSpec::new(self.command.clone(), name.into(), holds));
        self
    }

    /// The request contexts its command is sent with: sent without one, it
    /// dies before it is decided. Without it, none.
    #[must_use]
    pub(crate) fn context(
        mut self,
        declared: impl IntoIterator<Item = ContextKey>,
    ) -> DecisionSpec {
        self.declares.context = declared.into_iter().collect();
        self
    }
}
