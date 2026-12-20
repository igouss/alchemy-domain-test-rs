//! Views: read models keyed by what they are about, folding the events of
//! aggregates and of other views, and emitting events of their own.

use super::declared::Tags;
use super::{Fault, ReadGuard, Val, ValidatedRead};
use crate::Envelope;
use crate::block::{Name, Origin, StreamRef};
use crate::view::To;
use std::any::TypeId;
use std::rc::Rc;

/// One event on its way to a consumer of its source, before it is keyed.
#[derive(Clone, Copy, Debug)]
pub struct DeliveryVal<'a> {
    /// The instance (or the view key) it came from.
    pub source: &'a StreamRef,
    /// The event delivered, as its source recorded or emitted it.
    pub event: &'a Val,
    /// The source's state after it: the view's, or `()` for an aggregate.
    pub state: &'a Val,
    /// Where it was recorded: on the instance, or the view key that emitted
    /// it (whose command is the one it folded).
    pub envelope: Envelope<'a>,
}

/// One event, as a view folds it into one key.
#[derive(Clone, Copy, Debug)]
pub struct FoldVal<'a> {
    /// The view key being folded.
    pub key: &'a str,
    /// The route it reached the key through, if named.
    pub route: Option<&'a str>,
    /// The instance (or the view key) the event came from.
    pub source: &'a StreamRef,
    /// The event folded into the key, as its source recorded or emitted it.
    pub event: &'a Val,
    /// The source's state after the event: the view's, or `()` for an aggregate.
    pub state: &'a Val,
    /// Where it was recorded: on the instance, or the view key that emitted
    /// it (whose command is the one it folded).
    pub envelope: Envelope<'a>,
    /// Its place among the events the key folded, from 1.
    pub position: u64,
}

/// The keys (and routes) an event goes to.
pub(crate) type KeysOf = Rc<dyn Fn(&DeliveryVal<'_>) -> Result<Vec<To>, Fault>>;
/// Fold one event into a key's state, in place.
pub(crate) type FoldInto = Rc<dyn Fn(&mut Val, &FoldVal<'_>) -> Result<(), Fault>>;
/// The events a view emits for one it folded, given the key's state before and after.
pub(crate) type Emit = Rc<dyn Fn(&FoldVal<'_>, &Val, &Val) -> Result<Vec<Val>, Fault>>;

/// Each event to its source's id: what a consumer does unless it says otherwise.
pub(crate) fn by_source_id() -> KeysOf {
    Rc::new(|delivered: &DeliveryVal<'_>| Ok(vec![To::key(delivered.source.key())]))
}

/// How a view folds one source's events.
#[derive(Clone)]
pub struct ViewSourceSpec {
    pub(crate) origin: Origin,
    /// The Rust type of the source it was lowered from: the model's source of
    /// that name must be of it.
    pub(crate) ty: Option<TypeId>,
    pub(crate) on: Tags,
    pub(crate) keys: KeysOf,
    pub(crate) fold: FoldInto,
    pub(crate) emit: Emit,
}

impl std::fmt::Debug for ViewSourceSpec {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ViewSourceSpec").field("origin", &self.origin).finish_non_exhaustive()
    }
}

impl ViewSourceSpec {
    /// A source it folds: each event goes to the source's id, changes
    /// nothing and emits nothing, unless said otherwise.
    #[must_use]
    pub fn new(origin: Origin) -> ViewSourceSpec {
        ViewSourceSpec {
            origin,
            ty: None,
            on: Tags::Any,
            keys: by_source_id(),
            fold: Rc::new(|_: &mut Val, _: &FoldVal<'_>| Ok(())),
            emit: Rc::new(|_: &FoldVal<'_>, _: &Val, _: &Val| Ok(Vec::new())),
        }
    }

    /// The events it folds, by tag (upstream's `consumes`: a handler for
    /// the tag, or the tag among the view's `events`); the others pass it
    /// by. Without it, every event: a rewrite of the source's events
    /// reaches the view whatever they are.
    #[must_use]
    pub fn on<N: Into<Name>>(mut self, tags: impl IntoIterator<Item = N>) -> ViewSourceSpec {
        self.on = Tags::of(tags);
        self
    }

    /// The keys (and routes) each event goes to.
    #[must_use]
    pub fn keys(
        mut self,
        keys: impl Fn(&DeliveryVal<'_>) -> Result<Vec<To>, Fault> + 'static,
    ) -> ViewSourceSpec {
        self.keys = Rc::new(keys);
        self
    }

    /// How an event changes a key's state.
    #[must_use]
    pub fn fold(
        mut self,
        fold: impl Fn(&mut Val, &FoldVal<'_>) -> Result<(), Fault> + 'static,
    ) -> ViewSourceSpec {
        self.fold = Rc::new(fold);
        self
    }

    /// What the view emits for an event, given the key's state before and after it.
    #[must_use]
    pub fn emit(
        mut self,
        emit: impl Fn(&FoldVal<'_>, &Val, &Val) -> Result<Vec<Val>, Fault> + 'static,
    ) -> ViewSourceSpec {
        self.emit = Rc::new(emit);
        self
    }
}

/// A checked view in a built model: its read guard, if any, is validated.
#[derive(Debug, Clone)]
pub(crate) struct ViewDef {
    pub(crate) name: Name,
    /// The Rust type it was lowered from.
    pub(crate) ty: Option<TypeId>,
    /// The state of a new key; `None`: it keeps none (each key's state is `()`).
    pub(crate) initial: Option<Val>,
    pub(crate) declares: Tags,
    pub(crate) sources: Vec<ViewSourceSpec>,
    /// Who may read it, judged on a key's state.
    pub(crate) guard: Option<ValidatedRead<Val>>,
}

/// A view, as the dynamic layer holds it.
#[derive(Debug, Clone)]
pub struct ViewSpec {
    pub(crate) name: Name,
    /// The Rust type it was lowered from.
    pub(crate) ty: Option<TypeId>,
    /// The state of a new key; `None`: it keeps none (each key's state is `()`).
    pub(crate) initial: Option<Val>,
    pub(crate) declares: Tags,
    pub(crate) sources: Vec<ViewSourceSpec>,
    /// Who may read it, judged on a key's state.
    pub(crate) guard: ReadGuard<Val>,
}

impl ViewSpec {
    /// A view named `name` that keeps no state and emits anything.
    pub fn new(name: impl Into<Name>) -> ViewSpec {
        ViewSpec {
            name: name.into(),
            ty: None,
            initial: None,
            declares: Tags::Any,
            sources: Vec::new(),
            guard: ReadGuard::new(),
        }
    }

    /// The state of a key no event reached yet.
    #[must_use]
    pub fn initial(mut self, initial: Val) -> ViewSpec {
        self.initial = Some(initial);
        self
    }

    /// The events it may emit, by tag: emitting another fails the story with
    /// a `DefinitionError`, and is not emitted.
    #[must_use]
    pub fn events<N: Into<Name>>(mut self, tags: impl IntoIterator<Item = N>) -> ViewSpec {
        self.declares = Tags::of(tags);
        self
    }

    #[must_use]
    pub(crate) fn guarded(mut self, guard: ReadGuard<Val>) -> ViewSpec {
        self.guard = guard;
        self
    }

    /// A source it folds.
    #[must_use]
    pub fn source(mut self, source: ViewSourceSpec) -> ViewSpec {
        self.sources.push(source);
        self
    }
}
