//! What a host reads: an instance's state, version and stored events, a
//! view key's state, a stream key's entries, and the answers of queries.

use crate::aggregate::lower::state_of;
use crate::aggregate::{Aggregate, Ref};
use crate::definition::BlockKind;
use crate::dynamic::{Key, StreamRef, Val};
use crate::message::{Defect, Exit, typed};
use crate::projection::{Entry, Stream};
use crate::query::{AnswersPages, Page, PageOptions, Query};
use crate::runtime::{Asking, ask, query_at};
use crate::view::View;

use super::{Caller, Host, QueryError};

/// One event an instance holds, with its number on its stream. A rewrite
/// that removed events, or a compaction, leaves gaps in the numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct StoredEvent<E> {
    pub seq: u64,
    pub event: E,
}

impl Host {
    /// An instance's state now: its aggregate's initial state when it
    /// recorded nothing (or the model has no aggregate `A`).
    #[must_use]
    pub fn state<A: Aggregate>(&self, instance: &Ref<A>) -> A::State {
        state_of(&self.shared().borrow(), instance)
    }

    /// The number of an instance's last event: 0 when it recorded nothing.
    #[must_use]
    pub fn version<A: Aggregate>(&self, instance: &Ref<A>) -> u64 {
        self.version_at(&instance.stream())
    }

    /// The events an instance holds, oldest first, each with its number.
    #[must_use]
    pub fn events<A: Aggregate>(&self, instance: &Ref<A>) -> Vec<StoredEvent<A::Event>> {
        (self.stored_at(&instance.stream()).into_iter())
            .filter_map(|stored| {
                Some(StoredEvent {
                    seq: stored.seq,
                    event: stored.event.downcast_ref::<A::Event>()?.clone(),
                })
            })
            .collect()
    }

    /// One key of a view now, if any event reached it.
    #[must_use]
    pub fn view<V: View>(&self, key: &str) -> Option<V::State> {
        self.shared().borrow().world().view::<V>(key).cloned()
    }

    /// Every entry appended to a stream key so far, in order: its latest is
    /// the key's current value.
    #[must_use]
    pub fn entries<St: Stream>(&self, key: &str) -> Vec<Entry<St>> {
        self.shared().borrow().world().entries::<St>(key)
    }

    /// Ask a query its input (upstream's `Domain.query`): its answer. A
    /// paged query answers its first page, at its default size.
    ///
    /// # Errors
    /// Its rejection of the caller, or why it did not answer.
    pub fn query<Q: Query>(&self, input: Q::Input) -> Result<Q::Output, QueryError<Q::Rejection>> {
        self.query_with::<Q>(input, &PageOptions::new(), &Caller::default())
    }

    /// Ask a paged query for one page.
    ///
    /// # Errors
    /// As [`query`](Self::query).
    pub fn query_page<Q: AnswersPages>(
        &self,
        input: Q::Input,
        page: &PageOptions,
    ) -> Result<Page<Q::Row>, QueryError<Q::Rejection>> {
        self.query_with::<Q>(input, page, &Caller::default())
    }

    /// Ask a query as a caller (who it is, through the services it
    /// provides), for a page of a paged one: [`query`](Self::query) with
    /// its options.
    ///
    /// # Errors
    /// As [`query`](Self::query).
    pub fn query_with<Q: Query>(
        &self,
        input: Q::Input,
        page: &PageOptions,
        caller: &Caller,
    ) -> Result<Q::Output, QueryError<Q::Rejection>> {
        let asked = self.ask_keyed(&Key::of::<Q>(), Q::NAME, &Val::new(input), page, caller);
        let typed_as = |value: &Val, what| {
            typed::<Q::Output>(value, what)
                .cloned()
                .map_err(|fault| QueryError::Defect(Defect::new(fault.to_string())))
        };
        match asked {
            Ok(answer) => typed_as(&answer, "an answer"),
            Err(QueryError::Rejected(rejection)) => {
                Err(
                    typed::<Q::Rejection>(&rejection, "a rejection").map_or_else(
                        |fault| QueryError::Defect(Defect::new(fault.to_string())),
                        |rejection| QueryError::Rejected(rejection.clone()),
                    ),
                )
            }
            Err(QueryError::Defect(defect)) => Err(QueryError::Defect(defect)),
            Err(QueryError::Faulted(fault)) => Err(QueryError::Faulted(fault)),
        }
    }

    /// Ask the query `name`, as the model knows it by `key`, its input.
    pub(crate) fn ask_keyed(
        &self,
        key: &Key,
        name: &str,
        input: &Val,
        page: &PageOptions,
        caller: &Caller,
    ) -> Result<Val, QueryError<Val>> {
        self.halted().map_err(QueryError::Faulted)?;
        let model = self.shared().borrow().model.clone();
        let Some(query) = query_at(&model, key) else {
            let absent = model.absent(BlockKind::Query, name);
            return Err(QueryError::Defect(Defect::new(absent.to_string())));
        };
        let asking = Asking {
            query,
            input,
            page,
            services: &self.services_of(caller),
            parent: self.parent_of(caller),
        };
        match ask(self.shared(), asking) {
            Ok(Exit::Success(answer)) => Ok(answer),
            Ok(Exit::Failure(rejection)) => Err(QueryError::Rejected(rejection)),
            Ok(Exit::Die(defect)) => Err(QueryError::Defect(defect)),
            Err(fault) => Err(QueryError::Faulted(fault)),
        }
    }

    /// The version of the instance on `stream`: 0 when it recorded nothing.
    pub(super) fn version_at(&self, stream: &StreamRef) -> u64 {
        let inner = self.shared().borrow();
        inner.stream(stream).map_or(0, |instance| instance.version)
    }

    /// The events the instance on `stream` holds, each with its number.
    pub(super) fn stored_at(&self, stream: &StreamRef) -> Vec<StoredEvent<Val>> {
        let inner = self.shared().borrow();
        inner.stream(stream).map_or_else(Vec::new, |instance| {
            (instance.events.iter())
                .map(|recorded| StoredEvent {
                    seq: recorded.seq,
                    event: recorded.event.clone(),
                })
                .collect()
        })
    }
}
