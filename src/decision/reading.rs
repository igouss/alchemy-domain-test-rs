//! What reads a decision's instances, and lists the aggregates it reads:
//! `pub` for the signatures of `Reads`, in a
//! module of its own so that no path outside the crate names them.

use super::Slot;
use crate::Aggregate;
use crate::dynamic::{Fault, Key, SlotVal, Val};
use crate::message::typed;
use std::cell::RefCell;
use std::marker::PhantomData;
use std::rc::Rc;

/// The aggregates a decision reads, as its [`Reads`](crate::decision::Reads) type lists them.
#[derive(Debug, Default)]
pub struct AggregateList(pub(super) Vec<Key>);

impl AggregateList {
    pub(super) fn add<A: Aggregate>(&mut self) -> &mut Self {
        let listed = Key::of::<A>();
        if !self.0.contains(&listed) {
            self.0.push(listed);
        }
        self
    }
}

/// The events a decision records, in the order it records them, by the
/// read (its place among the reader's) they are recorded on.
pub(super) type Log = Rc<RefCell<Vec<(usize, Val)>>>;

/// Reads the instances a decision names, one slot at a time.
pub struct SlotReader<'a> {
    reads: &'a [SlotVal],
    next: usize,
    log: Option<Log>,
}

impl std::fmt::Debug for SlotReader<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SlotReader")
            .field("next", &self.next)
            .field("total", &self.reads.len())
            .finish_non_exhaustive()
    }
}

impl<'a> SlotReader<'a> {
    pub(super) fn new(reads: &'a [SlotVal], log: Option<Log>) -> SlotReader<'a> {
        SlotReader { reads, next: 0, log }
    }

    pub(super) fn slot<A: Aggregate>(&mut self, id: impl Into<String>) -> Result<Slot<A>, Fault> {
        let id = id.into();
        let read = self.next;
        self.next += 1;
        let found = self.reads.get(read).ok_or_else(|| {
            Fault::new(format!(
                "a decision read {} instances, and was handed {}",
                read + 1,
                self.reads.len()
            ))
        })?;
        let state = typed::<A::State>(found.state(), "a state")?.clone();
        Ok(Slot {
            id,
            state,
            version: found.version(),
            read,
            log: self.log.clone(),
            aggregate: PhantomData,
        })
    }
}
