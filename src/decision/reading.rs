//! What reads a decision's instances, and lists the aggregates it reads:
//! `pub` for the signatures of `Reads`, in a
//! module of its own so that no path outside the crate names them.

use super::Slot;
use crate::Aggregate;
use crate::block::Name;
use crate::dynamic::{Fault, SlotVal};
use crate::message::typed;
use std::any::TypeId;
use std::marker::PhantomData;

/// The aggregates a decision reads, as its [`Reads`](crate::decision::Reads) type lists them.
#[derive(Debug, Default)]
pub struct AggregateList(pub(super) Vec<(&'static str, TypeId)>);

impl AggregateList {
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

    pub(super) fn done(self) -> Result<(), Fault> {
        self.fault.map_or(Ok(()), Err)
    }
}
