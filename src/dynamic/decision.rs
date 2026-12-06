//! Decisions: a command decided against several aggregate instances at once.

use super::declared::{Declares, Tags};
use super::{Fault, Name, StreamRef, Val};
use crate::aggregate::Cx;
use crate::verify::RuleId;
use std::any::TypeId;
use std::cell::RefCell;
use std::rc::Rc;

/// The instances a command involves, one per read, by aggregate and id; one
/// instance may be read more than once.
pub type ReadsOf = Rc<dyn Fn(&Val) -> Result<Vec<(Name, String)>, Fault>>;
/// Decide a command against every instance read: record events on them, or refuse it.
pub type DecideAcross = Rc<dyn Fn(&mut ReadsVal, &Val, &Cx<'_>) -> Result<Result<(), Val>, Fault>>;
/// The reply, from each read as it is after the events, and the events the
/// decision recorded, in the order it recorded them.
pub type ReplyAcross = Rc<dyn Fn(&[SlotVal], &[Val], &Val) -> Result<Val, Fault>>;
/// Whether a step a decision took keeps a rule.
pub type HoldsStep = Rc<dyn Fn(&StepVal<'_>) -> Result<bool, Fault>>;

/// One step a decision took (upstream's decision `Transition`): each read
/// as the decision read it and as it is after the events, the command, and
/// the events in the order it recorded them.
#[derive(Clone, Copy, Debug)]
pub struct StepVal<'a> {
    pub before: &'a [SlotVal],
    pub after: &'a [SlotVal],
    pub command: &'a Val,
    pub events: &'a [Val],
}

/// A rule every step of a decision keeps: one of its `transitions`.
#[derive(Clone)]
pub struct DecisionRuleSpec {
    /// `Decision.Rule`, as reports name it.
    pub(crate) id: RuleId,
    pub(crate) holds: HoldsStep,
}

impl std::fmt::Debug for DecisionRuleSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DecisionRuleSpec")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// One instance a decision read: its stream, and its state and version as
/// they were read (in a reply, as they are after the events).
#[derive(Clone, Debug)]
pub struct SlotVal {
    pub(crate) stream: StreamRef,
    pub(crate) state: Val,
    pub(crate) version: u64,
}

impl SlotVal {
    /// The instance's stream.
    #[must_use]
    pub fn stream(&self) -> &StreamRef {
        &self.stream
    }

    /// Its state: the initial state for one that has never committed.
    #[must_use]
    pub fn state(&self) -> &Val {
        &self.state
    }

    /// How many events it ever recorded.
    #[must_use]
    pub fn version(&self) -> u64 {
        self.version
    }
}

/// What a decision answered, in order: the events it records, by the read
/// they are recorded on, and what it answered that is not one.
pub(crate) type Log = Rc<RefCell<Vec<Recorded>>>;

/// One thing a decision answered.
#[derive(Clone, Debug)]
pub(crate) enum Recorded {
    /// An event recorded on the instance of the read at the index.
    On(usize, Val),
    /// Something that is not an event recorded on an instance it read, as it reads.
    Stray(String),
}

/// What a decision decides over: every instance it read, one per read, and
/// what it records on them. It can record only on a read: an instance it
/// did not read has no place here.
#[derive(Debug)]
pub struct ReadsVal {
    pub(crate) reads: Vec<SlotVal>,
    pub(crate) log: Log,
}

impl ReadsVal {
    /// Each read, in the order the decision named them.
    #[must_use]
    pub fn reads(&self) -> &[SlotVal] {
        &self.reads
    }

    /// Record an event on the instance of the read at `read`. Two reads of
    /// one instance are one instance: what either records commits on it, in
    /// the order recorded.
    ///
    /// # Errors
    /// A [`Fault`] when there is no read at `read`.
    pub fn record(&self, read: usize, event: Val) -> Result<(), Fault> {
        if read >= self.reads.len() {
            return Err(Fault::new(format!(
                "a decision recorded on read {read}, and it read {}",
                self.reads.len()
            )));
        }
        self.log.borrow_mut().push(Recorded::On(read, event));
        Ok(())
    }

    /// Something `decide` answered that is not an event recorded on an
    /// instance it read (an event it did not record on one): upstream's
    /// `UnreadRecord`, a `DefinitionError` (`Transfer returned Sent, which
    /// is not an event recorded with ...`) of what sent the command, met in
    /// its place among what the decision recorded.
    /// Nothing commits. `returned` is how it reads there (upstream's
    /// `String(item._tag ?? item)`).
    pub fn stray(&self, returned: impl Into<String>) {
        self.log.borrow_mut().push(Recorded::Stray(returned.into()));
    }
}

/// A decision: the command it decides, the aggregates it may read, which
/// instances a command involves, and how it decides and replies. Every event
/// it records commits, or none does.
#[derive(Clone)]
pub struct DecisionSpec {
    /// Its name. A decision is found by the command it decides, never by
    /// its own type.
    pub(crate) name: Name,
    /// The command it decides: its name and the Rust type it was lowered from.
    pub(crate) command: Name,
    pub(crate) command_ty: Option<TypeId>,
    /// Every aggregate it may read, by name and the Rust type of the one it means.
    pub(crate) aggregates: Vec<(Name, Option<TypeId>)>,
    pub(crate) reads: ReadsOf,
    pub(crate) decide: DecideAcross,
    pub(crate) reply: ReplyAcross,
    /// The events its command records and the rejections it refuses with.
    pub(crate) declares: Declares,
    /// What every step it takes keeps.
    pub(crate) transitions: Vec<DecisionRuleSpec>,
}

impl std::fmt::Debug for DecisionSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DecisionSpec")
            .field("name", &self.name)
            .field("command", &self.command)
            .field("aggregates", &self.aggregates)
            .finish_non_exhaustive()
    }
}

impl DecisionSpec {
    /// A decision named `name` of the command named `command`.
    pub fn new(
        name: impl Into<Name>,
        command: impl Into<Name>,
        reads: impl Fn(&Val) -> Result<Vec<(Name, String)>, Fault> + 'static,
        decide: impl Fn(&mut ReadsVal, &Val, &Cx<'_>) -> Result<Result<(), Val>, Fault> + 'static,
        reply: impl Fn(&[SlotVal], &[Val], &Val) -> Result<Val, Fault> + 'static,
    ) -> DecisionSpec {
        DecisionSpec {
            name: name.into(),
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
    /// gives the other. As upstream's, nothing holds a command to it as it is
    /// decided: `Verify` holds every step that records an event to it, and
    /// reports a step that breaks it as `Decision.Rule`. A rule that cannot
    /// be read (its `Fault`) halts the run.
    #[must_use]
    pub fn transition(
        mut self,
        name: impl Into<Name>,
        holds: impl Fn(&StepVal<'_>) -> Result<bool, Fault> + 'static,
    ) -> DecisionSpec {
        self.transitions.push(DecisionRuleSpec {
            id: RuleId::new(self.name.clone(), name.into()),
            holds: Rc::new(holds),
        });
        self
    }

    /// The events its command records, by tag (upstream's command
    /// `events`). Recording another is a `DefinitionError` (`Transfer.decide.Transfer
    /// returned 'X', which Transfer does not declare in events`) of what
    /// sent the command, and nothing commits. Without it, any of the events
    /// the aggregates it reads declare.
    #[must_use]
    pub fn events<N: Into<Name>>(mut self, tags: impl IntoIterator<Item = N>) -> DecisionSpec {
        self.declares.events = Tags::of(tags);
        self
    }

    /// The rejections its command refuses with, by tag (upstream's command
    /// `rejects`). Refusing with another is a `DefinitionError` (`... does
    /// not declare in rejects`) of what sent the command. Without it, any.
    #[must_use]
    pub fn rejects<N: Into<Name>>(mut self, tags: impl IntoIterator<Item = N>) -> DecisionSpec {
        self.declares.rejects = Tags::of(tags);
        self
    }

    /// An aggregate it may read: the model must host it.
    #[must_use]
    pub fn reads_aggregate(mut self, aggregate: impl Into<Name>) -> DecisionSpec {
        let aggregate = aggregate.into();
        if !self.aggregates.iter().any(|(known, _)| *known == aggregate) {
            self.aggregates.push((aggregate, None));
        }
        self
    }

    /// Its name.
    #[must_use]
    pub fn name(&self) -> &Name {
        &self.name
    }
}
