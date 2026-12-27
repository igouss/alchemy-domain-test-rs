//! What a host reads: as it holds it, or judged as a client reads it.

use crate::Aggregate;
use crate::Message;
use crate::View;
use crate::aggregate::Ref;
use crate::aggregate::state_of;
use crate::block::StreamRef;
use crate::dynamic::{Key, Val};
use crate::message::typed;
use crate::query::{Page, PageOptions, PagedQuery, Query};
use crate::read::ReadMode;
use crate::runtime::{Asking, Judging, ReadOf, ReadTarget, ask, judge_read};
use crate::stream::{Entry, Stream, entries_of, entry_of};
use crate::{Defect, Exit};
use std::borrow::Borrow;

use super::{Caller, Host, HostError};

/// One event an instance holds, with its number on its stream. A rewrite
/// that removed events, or a compaction, leaves gaps in the numbers.
/// See [the module's example](crate::host#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct StoredEvent<E> {
    /// Its number on the instance's stream, from 1.
    pub seq: u64,
    /// The event as the instance holds it now: as a rewrite left it, if one changed it.
    pub event: E,
}

impl Host {
    /// An instance's state now: its aggregate's initial state when it
    /// recorded nothing.
    ///
    /// # Errors
    /// The model holds no aggregate of `A`'s name and type.
    pub fn state<A: Aggregate>(
        &self,
        instance: impl Borrow<Ref<A>>,
    ) -> Result<A::State, HostError> {
        self.model().aggregate_of(&Key::of::<A>()).map_err(HostError::NotInModel)?;
        Ok(state_of(self.model(), &self.rt.state(), instance.borrow()))
    }

    /// The number of an instance's last event: 0 when it recorded nothing.
    ///
    /// # Errors
    /// As [`state`](Self::state).
    pub fn version<A: Aggregate>(&self, instance: impl Borrow<Ref<A>>) -> Result<u64, HostError> {
        self.model().aggregate_of(&Key::of::<A>()).map_err(HostError::NotInModel)?;
        Ok(self.version_at(&instance.borrow().stream()))
    }

    /// The events an instance holds, oldest first, each with its number.
    ///
    /// # Errors
    /// As [`state`](Self::state).
    pub fn events<A: Aggregate>(
        &self,
        instance: impl Borrow<Ref<A>>,
    ) -> Result<Vec<StoredEvent<A::Event>>, HostError> {
        self.model().aggregate_of(&Key::of::<A>()).map_err(HostError::NotInModel)?;
        Ok((self.stored_at(&instance.borrow().stream()).into_iter())
            .filter_map(|stored| {
                Some(StoredEvent {
                    seq: stored.seq,
                    event: stored.event.downcast_ref::<A::Event>()?.clone(),
                })
            })
            .collect())
    }

    /// One key of a view now, if any event reached it.
    ///
    /// # Errors
    /// The model holds no view of `V`'s name and type.
    pub fn view<V: View>(&self, _: V, key: &str) -> Result<Option<V::State>, HostError> {
        self.model().view_of(&Key::of::<V>()).map_err(HostError::NotInModel)?;
        Ok(self.rt.state().view_state::<V>(key).cloned())
    }

    /// Every entry appended to a stream key so far, in order: its latest is
    /// the key's current value.
    ///
    /// # Errors
    /// The model holds no stream of `St`'s name and type.
    pub fn entries<St: Stream>(&self, _: St, key: &str) -> Result<Vec<Entry<St>>, HostError> {
        self.model().stream_of(&Key::of::<St>()).map_err(HostError::NotInModel)?;
        Ok(self.rt.state().entries_at::<St>(key))
    }

    /// One key of a view, read as a client reads it (upstream's `get`
    /// through an Api): judged first by the view's validator, from what
    /// `caller` provides and the key's state; then the state, if any event
    /// reached the key. [`view`](Self::view) reads it unjudged.
    ///
    /// # Errors
    /// The view's rejection of the caller, or why it was not read.
    pub fn view_as<V: View>(
        &self,
        _: V,
        key: &str,
        caller: &Caller,
    ) -> Result<Option<V::State>, HostError<V::Rejection>> {
        let at = self.model().view_at(&Key::of::<V>()).map_err(HostError::NotInModel)?;
        self.judged_read(ReadOf::View(at), ReadMode::Get, key, caller, |target| match target {
            ReadTarget::View(state) => state.and_then(|s| s.downcast_ref::<V::State>()).cloned(),
            ReadTarget::Stream(_) => None,
        })
        .map_err(typed_error)
    }

    /// A stream key's latest entry, read as a client reads it (upstream's
    /// `peek`): judged first by the stream's validator, on that entry.
    ///
    /// # Errors
    /// The stream's rejection of the caller, or why it was not read.
    pub fn peek_as<St: Stream>(
        &self,
        _: St,
        key: &str,
        caller: &Caller,
    ) -> Result<Option<Entry<St>>, HostError<St::Rejection>> {
        let at = self.model().stream_of(&Key::of::<St>()).map_err(HostError::NotInModel)?;
        self.judged_read(ReadOf::Stream(at), ReadMode::Get, key, caller, |target| match target {
            ReadTarget::Stream(Some(log)) => {
                log.last().and_then(|stored| entry_of::<St>(&stored.entry))
            }
            ReadTarget::Stream(None) | ReadTarget::View(_) => None,
        })
        .map_err(typed_error)
    }

    /// Every entry of a stream key, read as a client reads it (upstream's
    /// `list`): judged first by the stream's validator, on the key's latest
    /// entry. [`entries`](Self::entries) reads them unjudged.
    ///
    /// # Errors
    /// The stream's rejection of the caller, or why it was not read.
    pub fn entries_as<St: Stream>(
        &self,
        _: St,
        key: &str,
        caller: &Caller,
    ) -> Result<Vec<Entry<St>>, HostError<St::Rejection>> {
        let at = self.model().stream_of(&Key::of::<St>()).map_err(HostError::NotInModel)?;
        self.judged_read(ReadOf::Stream(at), ReadMode::List, key, caller, |target| match target {
            ReadTarget::Stream(Some(log)) => entries_of::<St>(log),
            ReadTarget::Stream(None) | ReadTarget::View(_) => Vec::new(),
        })
        .map_err(typed_error)
    }

    /// Ask a query its input (upstream's `Domain.query`): its answer. A
    /// paged query answers its first page, at its default size.
    ///
    /// # Errors
    /// Its rejection of the caller, or why it did not answer.
    pub fn query<Q: Query>(
        &self,
        query: Q,
        input: Q::Input,
    ) -> Result<Q::Output, HostError<Q::Rejection>> {
        self.query_with(query, input, &PageOptions::new(), &Caller::default())
    }

    /// Ask a paged query for one page.
    ///
    /// # Errors
    /// As [`query`](Self::query).
    pub fn query_page<Q: PagedQuery>(
        &self,
        query: Q,
        input: Q::Input,
        page: &PageOptions,
    ) -> Result<Page<Q::Row>, HostError<Q::Rejection>> {
        self.query_with(query, input, page, &Caller::default())
    }

    /// Ask a query as `caller`, without constructing [`PageOptions`].
    ///
    /// # Errors
    /// As [`query`](Self::query).
    pub fn query_as<Q: Query>(
        &self,
        query: Q,
        input: Q::Input,
        caller: &Caller,
    ) -> Result<Q::Output, HostError<Q::Rejection>> {
        self.query_with(query, input, &PageOptions::new(), caller)
    }

    /// Ask a paged query for one page as `caller`.
    ///
    /// # Errors
    /// As [`query`](Self::query).
    pub fn query_page_as<Q: PagedQuery>(
        &self,
        query: Q,
        input: Q::Input,
        page: &PageOptions,
        caller: &Caller,
    ) -> Result<Page<Q::Row>, HostError<Q::Rejection>> {
        self.query_with(query, input, page, caller)
    }

    /// Ask a query as a caller (who it is, through the services it
    /// provides), for a page of a paged one: [`query`](Self::query) with
    /// its options.
    ///
    /// # Errors
    /// As [`query`](Self::query).
    pub fn query_with<Q: Query>(
        &self,
        _: Q,
        input: Q::Input,
        page: &PageOptions,
        caller: &Caller,
    ) -> Result<Q::Output, HostError<Q::Rejection>> {
        let answer = self.ask_keyed(&Key::of::<Q>(), &Val::new(input), page, caller);
        typed::<Q::Output>(&answer.map_err(typed_error)?, "an answer")
            .cloned()
            .map_err(|fault| HostError::Defect(Defect::new(fault.to_string())))
    }

    pub(crate) fn ask_keyed(
        &self,
        key: &Key,
        input: &Val,
        page: &PageOptions,
        caller: &Caller,
    ) -> Result<Val, HostError<Val>> {
        self.halted()?;
        let query = self.model().query_of(key).map_err(HostError::NotInModel)?;
        let asking = Asking {
            query,
            input,
            page,
            services: &self.services_of(caller),
            parent: self.parent_of(caller.parent.as_ref()),
        };
        match ask(&self.rt, asking) {
            Ok(Exit::Success(answer)) => Ok(answer),
            Ok(Exit::Failure(rejection)) => Err(HostError::Rejected(rejection)),
            Ok(Exit::Die(defect)) => Err(HostError::Defect(defect)),
            Err(fault) => Err(HostError::Faulted(fault)),
        }
    }

    fn judged_read<T>(
        &self,
        read: ReadOf,
        mode: ReadMode,
        key: &str,
        caller: &Caller,
        project: impl FnOnce(ReadTarget<'_>) -> T,
    ) -> Result<T, HostError<Val>> {
        self.halted()?;
        let services = &self.services_of(caller);
        let judging =
            Judging { read, mode, key, services, parent: self.parent_of(caller.parent.as_ref()) };
        match judge_read(&self.rt, judging, project) {
            Ok(Exit::Success(value)) => Ok(value),
            Ok(Exit::Failure(rejection)) => Err(HostError::Rejected(rejection)),
            Ok(Exit::Die(defect)) => Err(HostError::Defect(defect)),
            Err(fault) => Err(HostError::Faulted(fault)),
        }
    }

    pub(super) fn version_at(&self, stream: &StreamRef) -> u64 {
        let inner = self.rt.state();
        (inner.stream(self.model(), stream)).map_or(0, |instance| instance.version)
    }

    pub(super) fn stored_at(&self, stream: &StreamRef) -> Vec<StoredEvent<Val>> {
        let inner = self.rt.state();
        (inner.stream(self.model(), stream)).map_or_else(Vec::new, |instance| {
            (instance.events.iter())
                .map(|recorded| StoredEvent { seq: recorded.seq, event: recorded.event.clone() })
                .collect()
        })
    }
}

fn typed_error<R: Message>(error: HostError<Val>) -> HostError<R> {
    error.or_rejected(|rejection| {
        typed::<R>(&rejection, "a rejection").map_or_else(
            |fault| HostError::Defect(Defect::new(fault.to_string())),
            |rejection| HostError::Rejected(rejection.clone()),
        )
    })
}
