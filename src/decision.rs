//! Decisions: a command decided against several aggregate instances at once
//! (upstream's `Domain.Decision`, Decision.ts).

use crate::aggregate::Command;
use crate::aggregate::{Aggregate, Cx, Ref};
use crate::block::Block;
use crate::context::{Context, sent_without};
use crate::dynamic::{DecisionSpec, Fault, Name, ReadsVal, Recorded, SlotVal, StepVal, Val};
use crate::message::typed;
use crate::model::{Services, Written};
use std::any::TypeId;
use std::borrow::Cow;
use std::fmt;
use std::marker::PhantomData;

/// A command decided against several aggregate instances at once. It reads
/// the instances the command names, decides against all of their states
/// together, and records events on them. Every event commits, or none does:
/// a transfer never debits one account without crediting the other.
///
/// A decision keeps no state of its own. Each instance folds what is recorded
/// on it with its own `evolve`, so views, projections and policies see those
/// events like any other, and each aggregate's rules hold of them.
///
/// What it reads is its [`Reads`]: a [`Slot`] per instance, a `Vec` of them
/// for several of one aggregate, or a tuple of those. A decision can record
/// only on what it read: an unread instance has no slot. The model hosts it
/// with [`decision`](crate::model::ModelBuilder::decision), and sends its command to it.
pub trait Decision: 'static {
    /// The command it decides, which names it, as upstream's command names
    /// its decision: `Decision.make(TransferMoney, ..)` is `TransferMoney`.
    type Command: Command;
    /// The instances it reads: `(Slot<Account>, Slot<Account>)`.
    type Reads: Reads;

    /// The ids of the instances a command involves, one per slot of
    /// [`Reads`](Self::Reads): `(cmd.from.clone(), cmd.to.clone())`.
    fn reads(command: &Self::Command) -> <Self::Reads as Reads>::Keys;

    /// Decide the command against every instance it read: record events on
    /// them with [`Slot::record`] (none at all is an accepted no-op), or
    /// refuse it. Pure, like an aggregate's `decide`: it reads the states,
    /// the command, the clock and what the command's middleware provided.
    ///
    /// # Errors
    /// The rejection the command is refused with: nothing is recorded.
    fn decide(
        reads: &mut Self::Reads,
        command: &Self::Command,
        cx: &Cx<'_, <Self::Command as Command>::Context>,
    ) -> Result<(), <Self::Command as Command>::Rejection>;

    /// The reply, from each instance as it is after the events.
    fn reply(after: &Self::Reads, command: &Self::Command) -> <Self::Command as Command>::Reply;

    /// What every step it takes keeps, about the instances together, which
    /// no one aggregate's rule can say: that a transfer takes from one
    /// account what it gives the other (upstream's decision `transitions`).
    /// As upstream's, nothing holds a command to them as it is decided:
    /// `Verify` holds every step that records an event to them.
    #[must_use]
    fn transitions() -> Vec<DecisionTransition<Self>>
    where
        Self: Sized,
    {
        Vec::new()
    }
}

/// A rule every step of a decision keeps, written with [`rule!`](crate::rule): see
/// [`Decision::transitions`].
#[derive(Debug)]
pub struct DecisionTransition<D: Decision> {
    /// How a report names the rule when a step breaks it.
    pub name: &'static str,
    /// The text it is written as, which a lock keeps.
    pub(crate) source: Cow<'static, str>,
    /// Whether a step of the decision keeps the rule: `false` breaks it.
    pub holds: fn(&DecisionStep<'_, D>) -> bool,
}

impl<D: Decision> DecisionTransition<D> {
    /// The rule `name`, kept by every step `holds` is `true` of.
    #[must_use]
    pub fn new(name: &'static str, holds: Written<fn(&DecisionStep<'_, D>) -> bool>) -> Self {
        DecisionTransition { name, source: holds.source, holds: holds.holds }
    }
}

/// One step a decision took (upstream's decision `Transition`): each
/// instance as it read it and as it is after the events, the command, the
/// events in the order it recorded them, and the request context the command
/// was sent with. It reads as an aggregate's [`Step`](crate::aggregate::Step) does.
#[derive(Debug)]
pub struct DecisionStep<'a, D: Decision> {
    before: &'a D::Reads,
    after: &'a D::Reads,
    command: &'a D::Command,
    events: &'a [Val],
    services: &'a Services,
}

impl<D: Decision> DecisionStep<'_, D> {
    /// Each instance as the decision read it.
    #[must_use]
    pub fn before(&self) -> &D::Reads {
        self.before
    }

    /// Each instance as it is after the events.
    #[must_use]
    pub fn after(&self) -> &D::Reads {
        self.after
    }

    /// The command the decision decided on this step.
    #[must_use]
    pub fn command(&self) -> &D::Command {
        self.command
    }

    /// Every event it recorded, on any instance, in the order recorded.
    #[must_use]
    pub fn events(&self) -> &[Val] {
        self.events
    }

    /// A request context the command was sent with (its middleware's, or a
    /// story's `provide`): `None` without one, as for a command that does not
    /// declare it. `decide` reads what its command declares with [`Cx::context`].
    #[must_use]
    pub fn get<T: 'static>(&self) -> Option<&T> {
        self.services.get()
    }

    /// The events it recorded that are `A`'s, in order.
    #[must_use]
    pub fn events_of<A: Aggregate>(&self, _: A) -> Vec<A::Event> {
        (self.events.iter()).filter_map(|event| event.downcast_ref::<A::Event>().cloned()).collect()
    }
}

/// What a decision reads: one instance ([`Slot<A>`]), any number of one
/// aggregate's (`Vec<Slot<A>>`), or a tuple of up to six of those (nested
/// for more). These are all: the aggregates a decision reads come from its
/// `Reads` type, so what the model checks it hosts and what the decision
/// reads cannot differ. A slot is named where `decide` takes the tuple apart:
/// `(from, to): &mut Self::Reads`.
pub trait Reads: Sized + 'static + sealed::Slots {
    /// The ids that name the instances: a `String` for a slot, a
    /// `Vec<String>` for a `Vec` of them, a tuple for a tuple.
    type Keys: Clone;
}

mod sealed {
    use super::{AggregateList, Reader, Reads};

    /// How a [`Reads`] is read: sealed, so that only the library's own
    /// shapes are `Reads`.
    pub trait Slots {
        /// Every aggregate it may read: the model checks it hosts each one,
        /// and a proof of one of them does not cover what the decision records.
        fn aggregates(list: &mut AggregateList);

        /// Read the instances `keys` names.
        fn read(keys: <Self as Reads>::Keys, reader: &mut Reader<'_>) -> Self
        where
            Self: Reads;
    }
}

use sealed::Slots;

/// What reads a decision's instances, and lists the aggregates it reads:
/// `pub` for the signatures of the sealed [`Slots`], in a
/// module of its own so that no path outside the crate names them.
mod reading {
    use super::Slot;
    use crate::aggregate::Aggregate;
    use crate::dynamic::{Fault, Name, SlotVal};
    use crate::message::typed;
    use std::any::TypeId;
    use std::marker::PhantomData;

    /// The aggregates a decision reads, as its [`Reads`](crate::decision::Reads) type lists them.
    #[derive(Debug, Default)]
    pub struct AggregateList(pub(super) Vec<(&'static str, TypeId)>);

    impl AggregateList {
        /// An aggregate it reads.
        pub(super) fn add<A: Aggregate>(&mut self) -> &mut Self {
            let listed = (A::NAME, TypeId::of::<A>());
            if !self.0.contains(&listed) {
                self.0.push(listed);
            }
            self
        }
    }

    /// The events a decision records, in the order it records them, by the
    /// read (its place among the reader's) they are recorded on.
    pub(super) use crate::dynamic::Log;

    /// What a reader reads from: nothing (it only names the instances), or
    /// what the runtime read, one read per slot in the order read.
    pub(super) enum Source<'a> {
        Names,
        Reads(&'a [SlotVal]),
    }

    /// Reads the instances a decision names, one slot at a time.
    pub struct Reader<'a> {
        source: Source<'a>,
        /// Every slot's aggregate and id, in the order read.
        pub(super) names: Vec<(Name, String)>,
        log: Log,
        /// Why a slot could not be read as its aggregate's.
        fault: Option<Fault>,
    }

    impl std::fmt::Debug for Reader<'_> {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("Reader")
                .field("names", &self.names)
                .field("fault", &self.fault)
                .finish_non_exhaustive()
        }
    }

    impl<'a> Reader<'a> {
        pub(super) fn new(source: Source<'a>, log: Log) -> Reader<'a> {
            Reader { source, names: Vec::new(), log, fault: None }
        }

        pub(super) fn slot<A: Aggregate>(&mut self, id: impl Into<String>) -> Slot<A> {
            let id = id.into();
            let read = self.names.len();
            self.names.push((Name::of_static(A::NAME), id.clone()));
            let (state, version) = match self.source {
                Source::Names => (A::State::default(), 0),
                Source::Reads(reads) => {
                    let found = reads.get(read).map(|read| {
                        typed::<A::State>(read.state(), "a state")
                            .map(|state| (state.clone(), read.version()))
                    });
                    match found {
                        Some(Ok(found)) => found,
                        Some(Err(fault)) => {
                            self.fault.get_or_insert(fault);
                            (A::State::default(), 0)
                        }
                        None => {
                            self.fault.get_or_insert(Fault::new(format!(
                                "a decision read {} instances, and was handed {}",
                                read + 1,
                                reads.len()
                            )));
                            (A::State::default(), 0)
                        }
                    }
                }
            };
            Slot { id, state, version, read, log: self.log.clone(), aggregate: PhantomData }
        }

        /// What it read, or why it could not.
        pub(super) fn done(self) -> Result<(), Fault> {
            self.fault.map_or(Ok(()), Err)
        }
    }
}

use reading::{AggregateList, Log, Reader, Source};

/// One instance a decision read: its id, its state and version as the
/// decision read them (in `reply`, as they are after its events), and
/// [`record`](Self::record) to record an event on it. Two slots of one
/// instance are one instance: each sees what the decision read, and what
/// either records commits on it, in the order recorded.
pub struct Slot<A: Aggregate> {
    id: String,
    state: A::State,
    version: u64,
    /// The read's place among the reader's.
    read: usize,
    log: Log,
    aggregate: PhantomData<fn() -> A>,
}

impl<A: Aggregate> Slot<A> {
    /// The id of the instance read: `a-1` of `Account/a-1`.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The instance read, to name it as any other [`Ref`] does.
    #[must_use]
    pub fn instance(&self) -> Ref<A> {
        Ref::new(self.id.clone())
    }

    /// Its state: `State::default()` for one that has never committed.
    #[must_use]
    pub fn state(&self) -> &A::State {
        &self.state
    }

    /// Its version: how many events it holds (`0` for one that has never committed).
    #[must_use]
    pub fn version(&self) -> u64 {
        self.version
    }

    /// Record an event on the instance. It folds it with its own `evolve`
    /// when the command commits.
    pub fn record(&mut self, event: A::Event) {
        self.log.borrow_mut().push(Recorded::On(self.read, Val::new(event)));
    }
}

impl<A: Aggregate> fmt::Debug for Slot<A> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Slot")
            .field("instance", &self.instance())
            .field("state", &self.state)
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

impl<A: Aggregate> Reads for Slot<A> {
    type Keys = String;
}

impl<A: Aggregate> Slots for Slot<A> {
    fn aggregates(list: &mut AggregateList) {
        list.add::<A>();
    }
    fn read(id: <Self as Reads>::Keys, reader: &mut Reader<'_>) -> Self {
        reader.slot(id)
    }
}

impl<A: Aggregate> Reads for Vec<Slot<A>> {
    type Keys = Vec<String>;
}

impl<A: Aggregate> Slots for Vec<Slot<A>> {
    fn aggregates(list: &mut AggregateList) {
        list.add::<A>();
    }
    fn read(ids: <Self as Reads>::Keys, reader: &mut Reader<'_>) -> Self {
        ids.into_iter().map(|id| reader.slot(id)).collect()
    }
}

macro_rules! tuple_reads {
    ($($r:ident $k:ident),+) => {
        impl<$($r: Reads),+> Reads for ($($r,)+) {
            type Keys = ($($r::Keys,)+);
        }

        impl<$($r: Reads),+> Slots for ($($r,)+) {
            fn aggregates(list: &mut AggregateList) {
                $($r::aggregates(list);)+
            }
            fn read(($($k,)+): <Self as Reads>::Keys, reader: &mut Reader<'_>) -> Self {
                ($($r::read($k, reader),)+)
            }
        }
    };
}

tuple_reads!(R1 k1, R2 k2);
tuple_reads!(R1 k1, R2 k2, R3 k3);
tuple_reads!(R1 k1, R2 k2, R3 k3, R4 k4);
tuple_reads!(R1 k1, R2 k2, R3 k3, R4 k4, R5 k5);
tuple_reads!(R1 k1, R2 k2, R3 k3, R4 k4, R5 k5, R6 k6);

/// A decision, lowered: it reads the instances its command names, decides
/// on their slots, and replies from them as they are after its events.
pub(crate) fn decision_spec<D: Decision>() -> DecisionSpec {
    let mut list = AggregateList::default();
    D::Reads::aggregates(&mut list);
    let name = <D::Command as Block>::NAME;
    let spec = DecisionSpec::new(
        name,
        |command: &Val| {
            let command = typed::<D::Command>(command, "a command")?;
            let mut reader = Reader::new(Source::Names, Log::default());
            let _ = D::Reads::read(D::reads(command), &mut reader);
            Ok(reader.names)
        },
        |recording: &mut ReadsVal, command: &Val, cx: &Cx<'_>| {
            let command = typed::<D::Command>(command, "a command")?;
            let cx = cx
                .declaring::<<D::Command as Command>::Context>()
                .map_err(|missing| Fault::new(sent_without(name, &missing).to_string()))?;
            let mut reader = Reader::new(Source::Reads(recording.reads()), recording.log.clone());
            let mut slots = D::Reads::read(D::reads(command), &mut reader);
            reader.done()?;
            Ok(D::decide(&mut slots, command, &cx).map_err(Val::new))
        },
        |after: &[SlotVal], _: &[Val], command: &Val| {
            let command = typed::<D::Command>(command, "a command")?;
            let mut reader = Reader::new(Source::Reads(after), Log::default());
            let slots = D::Reads::read(D::reads(command), &mut reader);
            reader.done()?;
            Ok(Val::new(D::reply(&slots, command)))
        },
    );
    let spec = D::transitions().into_iter().fold(spec, |spec, rule| {
        let holds = rule.holds;
        let written = Written::new(rule.source, move |step: &StepVal<'_, [SlotVal]>| {
            let command = typed::<D::Command>(step.command, "a command")?;
            let slots = |reads: &[SlotVal]| {
                let mut reader = Reader::new(Source::Reads(reads), Log::default());
                let slots = D::Reads::read(D::reads(command), &mut reader);
                reader.done().map(|()| slots)
            };
            Ok(holds(&DecisionStep {
                before: &slots(step.before)?,
                after: &slots(step.after)?,
                command,
                events: step.events,
                services: step.services,
            }))
        });
        spec.transition(rule.name, written)
    });
    DecisionSpec {
        command_ty: Some(TypeId::of::<D::Command>()),
        aggregates: list
            .0
            .into_iter()
            .map(|(name, ty)| (Name::of_static(name), Some(ty)))
            .collect(),
        ..spec.context(<D::Command as Command>::Context::declared())
    }
}
