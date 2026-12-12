//! Aggregates and the commands they decide, as the dynamic layer holds them.

use super::declared::{Declares, Tags};
use super::{Fault, Val};
use crate::aggregate::{Cx, Envelope};
use crate::block::Name;
use crate::context::ContextKey;
use crate::message::Exit;
use crate::model::{Services, Written};
use crate::vault::Unsealed;
use crate::verify::RuleId;
use std::any::TypeId;
use std::borrow::Cow;
use std::fmt;
use std::rc::Rc;

/// Folds one event into an aggregate instance's state, in place.
pub type Evolve = Rc<dyn Fn(&mut Val, &Val, &Envelope<'_>) -> Result<(), Fault>>;
/// Whether a state keeps a rule.
pub type Holds = Rc<dyn Fn(&Val) -> Result<bool, Fault>>;
/// Whether a step keeps a rule: an aggregate's step (`S` is `Val`, its
/// instance's state) or a decision's (`[SlotVal]`, each instance it read).
///
/// [`SlotVal`]: super::SlotVal
pub type HoldsStep<S> = Rc<dyn Fn(&StepVal<'_, S>) -> Result<bool, Fault>>;
/// The id of the instance a command is for.
pub type Target = Rc<dyn Fn(&Val) -> Result<String, Fault>>;
/// The events a command records on the state, its rejection, or its death:
/// a defect of what sent the command (upstream's `UnhandledCommand`, say).
pub type Decide = Rc<dyn Fn(&Val, &Val, &Cx<'_>) -> Result<Exit<Vec<Val>, Val>, Fault>>;
/// A command's reply, from the state after its events and the events it recorded.
pub type Reply = Rc<dyn Fn(&Val, &[Val], &Val) -> Result<Val, Fault>>;

/// A rule every state of an aggregate keeps: an invariant.
#[derive(Clone)]
pub struct RuleSpec {
    pub(crate) name: Name,
    /// `Aggregate.Rule`, as reports name it.
    pub(crate) id: RuleId,
    /// The text it is written as, which a lock keeps.
    pub(crate) source: Cow<'static, str>,
    pub(crate) holds: Holds,
}

impl fmt::Debug for RuleSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RuleSpec")
            .field("name", &self.name)
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

/// One step (upstream's `Transition`): the states before the command and
/// after its events (an aggregate's instance's, `Val`, or each instance a
/// decision read, `[SlotVal]`), the command, the events in the order
/// recorded, and the services the command was sent with.
///
/// [`SlotVal`]: super::SlotVal
#[derive(Debug)]
pub struct StepVal<'a, S: ?Sized> {
    /// The state before the command: the instance's, or each instance the decision read.
    pub before: &'a S,
    /// The state after the command's events, in the shape `before` has.
    pub after: &'a S,
    /// The command decided, as a value.
    pub command: &'a Val,
    /// The events the command recorded, in the order recorded.
    pub events: &'a [Val],
    /// The services the command was sent with, its request contexts among them.
    pub services: &'a Services,
}

/// A rule every step keeps: one of an aggregate's or a decision's `transitions`.
pub struct TransitionSpec<S: ?Sized> {
    /// `Owner.Rule`, as reports name it.
    pub(crate) id: RuleId,
    /// The text it is written as, which a lock keeps.
    pub(crate) source: Cow<'static, str>,
    pub(crate) holds: HoldsStep<S>,
}

impl<S: ?Sized> Clone for TransitionSpec<S> {
    fn clone(&self) -> Self {
        TransitionSpec {
            id: self.id.clone(),
            source: self.source.clone(),
            holds: self.holds.clone(),
        }
    }
}

impl<S: ?Sized + 'static> TransitionSpec<S> {
    /// The rule `rule` of `owner`, as it is written.
    pub(crate) fn new(
        owner: Name,
        rule: Name,
        holds: Written<impl Fn(&StepVal<'_, S>) -> Result<bool, Fault> + 'static>,
    ) -> TransitionSpec<S> {
        let Written { source, holds } = holds;
        TransitionSpec { id: RuleId::new(owner, rule), source, holds: Rc::new(holds) }
    }
}

impl<S: ?Sized> fmt::Debug for TransitionSpec<S> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TransitionSpec").field("id", &self.id).finish_non_exhaustive()
    }
}

/// An aggregate: its name, the state of an instance that recorded nothing,
/// how an event changes the state, its rules, and the commands it decides.
/// Its streams are `name/id`.
#[derive(Clone)]
pub struct AggregateSpec {
    pub(crate) name: Name,
    /// The Rust type it was lowered from: a typed entry point finds it by it.
    pub(crate) ty: Option<TypeId>,
    pub(crate) initial: Val,
    pub(crate) evolve: Evolve,
    pub(crate) invariants: Vec<RuleSpec>,
    pub(crate) transitions: Vec<TransitionSpec<Val>>,
    /// The events it may record (a typed aggregate's event type declares them).
    pub(crate) events: Tags,
    pub(crate) commands: Vec<CommandSpec>,
}

impl fmt::Debug for AggregateSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AggregateSpec")
            .field("name", &self.name)
            .field("commands", &self.commands)
            .finish_non_exhaustive()
    }
}

impl AggregateSpec {
    /// An aggregate named `name`, whose instances start at `initial` and
    /// fold each event with `evolve`.
    pub fn new(
        name: impl Into<Name>,
        initial: Val,
        evolve: impl Fn(&mut Val, &Val, &Envelope<'_>) -> Result<(), Fault> + 'static,
    ) -> AggregateSpec {
        AggregateSpec {
            name: name.into(),
            ty: None,
            initial,
            evolve: Rc::new(evolve),
            invariants: Vec::new(),
            transitions: Vec::new(),
            events: Tags::Any,
            commands: Vec::new(),
        }
    }

    /// A rule every state keeps. `Verify` holds the state after every
    /// commit to it; a story or a host calls it when a rewrite refolds an
    /// instance, and refuses the rewrite when it does not hold, and, told to
    /// enforce invariants (`enforce_invariants`), on the state each command's
    /// events would leave, and refuses the command when it does not. It is
    /// written as a closure in [`rule!`](crate::rule), or as a function of
    /// another language, with its text: a lock keeps the text.
    #[must_use]
    pub fn invariant(
        mut self,
        name: impl Into<Name>,
        holds: Written<impl Fn(&Val) -> Result<bool, Fault> + 'static>,
    ) -> AggregateSpec {
        let name = name.into();
        let Written { source, holds } = holds;
        self.invariants.push(RuleSpec {
            id: RuleId::new(self.name.clone(), name.clone()),
            name,
            source,
            holds: Rc::new(holds),
        });
        self
    }

    /// A rule every step keeps: what no command may do, read over the step
    /// it took (the state before it and after its events, the command, the
    /// events and its services). `Verify` holds every step that records an
    /// event on an instance to it, a decision's too; a story never calls it.
    /// It is written as [`invariant`](Self::invariant)'s is.
    #[must_use]
    pub fn transition(
        mut self,
        name: impl Into<Name>,
        holds: Written<impl Fn(&StepVal<'_, Val>) -> Result<bool, Fault> + 'static>,
    ) -> AggregateSpec {
        self.transitions.push(TransitionSpec::new(self.name.clone(), name.into(), holds));
        self
    }

    /// The events it may record, by tag. Recording another (a command's
    /// event, a decision's, history, a roll-up, a rewrite's replacement) is
    /// a `DefinitionError` (`Counter does not declare event 'X'`) of what
    /// recorded it, and records nothing. (Recording one that holds a sealed
    /// value still plain is upstream's `Unsealed`, whatever it declares.)
    #[must_use]
    pub fn events<N: Into<Name>>(mut self, tags: impl IntoIterator<Item = N>) -> AggregateSpec {
        self.events = Tags::of(tags);
        self
    }

    /// A command it decides.
    #[must_use]
    pub fn command(mut self, command: CommandSpec) -> AggregateSpec {
        self.commands.push(command);
        self
    }

    /// Its name.
    #[must_use]
    pub fn name(&self) -> &Name {
        &self.name
    }

    /// Whether it declares every one of `events`: the first it does not, if any.
    pub(crate) fn declares(&self, events: &[Val]) -> Result<(), UndeclaredEvent> {
        events.iter().try_for_each(|event| self.declares_one(event))
    }

    fn declares_one(&self, event: &Val) -> Result<(), UndeclaredEvent> {
        if self.events.holds(event.tag()) {
            return Ok(());
        }
        Err(UndeclaredEvent { aggregate: self.name.clone(), event: event.tag().to_string() })
    }

    /// Whether its streams store every one of `events`: the first that is
    /// not one it declares, or that holds a value still plain, if any. Each
    /// event is checked for both before the next, as upstream's Kernel
    /// checks each event it commits.
    pub(crate) fn stores(&self, events: &[Val]) -> Result<(), Unstorable> {
        for event in events {
            self.declares_one(event)?;
            Unsealed::check(std::slice::from_ref(event))?;
        }
        Ok(())
    }
}

/// Why an aggregate's stream does not store an event, which upstream's
/// Kernel dies with as it commits one: a defect of whatever recorded it.
#[derive(Clone, Debug)]
pub(crate) enum Unstorable {
    /// The aggregate does not declare it.
    Undeclared(UndeclaredEvent),
    /// It holds a value still plain.
    Unsealed(Unsealed),
}

impl From<UndeclaredEvent> for Unstorable {
    fn from(undeclared: UndeclaredEvent) -> Unstorable {
        Unstorable::Undeclared(undeclared)
    }
}

impl From<Unsealed> for Unstorable {
    fn from(unsealed: Unsealed) -> Unstorable {
        Unstorable::Unsealed(unsealed)
    }
}

/// As a failed step and a died task say it: the defect, tag first.
impl fmt::Display for Unstorable {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unstorable::Undeclared(undeclared) => undeclared.fmt(f),
            Unstorable::Unsealed(unsealed) => unsealed.fmt(f),
        }
    }
}

/// An event an aggregate is given to record that it does not declare:
/// upstream's `UndeclaredEvent` (DefinitionError.ts), a defect of whatever
/// recorded it.
#[derive(Clone, Debug)]
pub(crate) struct UndeclaredEvent {
    aggregate: Name,
    event: String,
}

impl fmt::Display for UndeclaredEvent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DefinitionError: {} does not declare event '{}'", self.aggregate, self.event)
    }
}

/// A command an aggregate decides: the instance it is for, the events it
/// records or its rejection, and the reply.
#[derive(Clone)]
pub struct CommandSpec {
    pub(crate) name: Name,
    /// The Rust type it was lowered from: a typed send finds it by it.
    pub(crate) ty: Option<TypeId>,
    pub(crate) target: Target,
    pub(crate) decide: Decide,
    pub(crate) reply: Reply,
    /// The events it records and the rejections it refuses with.
    pub(crate) declares: Declares,
}

impl fmt::Debug for CommandSpec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CommandSpec").field("name", &self.name).finish_non_exhaustive()
    }
}

impl CommandSpec {
    /// A command named `name`: `target` gives the id of its instance,
    /// `decide` the events it records on the instance's state (or its
    /// rejection, or its death: the command dies, and nothing it decided
    /// commits), and `reply` its reply from the state after them and the
    /// events (in the order recorded).
    pub fn new(
        name: impl Into<Name>,
        target: impl Fn(&Val) -> Result<String, Fault> + 'static,
        decide: impl Fn(&Val, &Val, &Cx<'_>) -> Result<Exit<Vec<Val>, Val>, Fault> + 'static,
        reply: impl Fn(&Val, &[Val], &Val) -> Result<Val, Fault> + 'static,
    ) -> CommandSpec {
        CommandSpec {
            name: name.into(),
            ty: None,
            target: Rc::new(target),
            decide: Rc::new(decide),
            reply: Rc::new(reply),
            declares: Declares::default(),
        }
    }

    /// The events it records, by tag (upstream's command `events`). A
    /// `decide` that answers another is a `DefinitionError`
    /// (`Counter.decide.Add returned 'X', which Add does not declare in
    /// events`) of what sent the command, and nothing it decided commits.
    /// Without it, any of the events its aggregate declares.
    #[must_use]
    pub fn events<N: Into<Name>>(mut self, tags: impl IntoIterator<Item = N>) -> CommandSpec {
        self.declares.events = Tags::of(tags);
        self
    }

    /// The rejections it refuses with, by tag (upstream's command
    /// `rejects`). A `decide` that refuses with another is a
    /// `DefinitionError` (`... which Add does not declare in rejects`) of
    /// what sent the command. Without it, any.
    #[must_use]
    pub fn rejects<N: Into<Name>>(mut self, tags: impl IntoIterator<Item = N>) -> CommandSpec {
        self.declares.rejects = Tags::of(tags);
        self
    }

    /// The request contexts it is sent with (what upstream's command
    /// middleware `provides`): sent without one, it dies before it is
    /// decided. Without it, none.
    #[must_use]
    pub fn context(mut self, declared: impl IntoIterator<Item = ContextKey>) -> CommandSpec {
        self.declares.context = declared.into_iter().collect();
        self
    }

    /// Its name.
    #[must_use]
    pub fn name(&self) -> &Name {
        &self.name
    }
}
