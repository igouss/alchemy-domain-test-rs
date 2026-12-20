use super::Name;
use std::fmt;
use std::sync::Arc;

/// Where a source's events come from: an aggregate's instances, or a view's
/// keys (the events it emits). See [the module's example](crate::block#examples).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Origin {
    /// An aggregate's instances, by the aggregate's name.
    Aggregate(Name),
    /// A view's keys, by the view's name.
    View(Name),
}

impl Origin {
    /// The aggregate's or the view's name.
    #[must_use]
    pub fn name(&self) -> &Name {
        match self {
            Origin::Aggregate(name) | Origin::View(name) => name,
        }
    }
}

impl fmt::Display for Origin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Origin::Aggregate(name) => write!(f, "the aggregate {name}"),
            Origin::View(name) => write!(f, "the view {name}"),
        }
    }
}

/// One stream: an aggregate instance's events (`Account/a-1`), or one key of
/// a view's emitted events (`LargeMovements/a-1`).
/// See [the module's example](crate::block#examples).
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct StreamRef {
    origin: Origin,
    key: Arc<str>,
}

impl StreamRef {
    /// The stream of one key of a source.
    #[must_use]
    pub fn new(origin: Origin, key: impl AsRef<str>) -> StreamRef {
        StreamRef { origin, key: Arc::from(key.as_ref()) }
    }

    /// An aggregate instance's stream.
    #[must_use]
    pub fn aggregate(aggregate: impl Into<Name>, id: impl AsRef<str>) -> StreamRef {
        StreamRef::new(Origin::Aggregate(aggregate.into()), id)
    }

    /// An aggregate instance's stream, typed by the [`Aggregate`](crate::Aggregate) `A`.
    #[must_use]
    pub fn of_aggregate<A: crate::Aggregate>(id: impl AsRef<str>) -> StreamRef {
        StreamRef::aggregate(Name::of_static(A::NAME), id)
    }

    /// One view key's emitted events.
    #[must_use]
    pub fn view(view: impl Into<Name>, key: impl AsRef<str>) -> StreamRef {
        StreamRef::new(Origin::View(view.into()), key)
    }

    /// One view key's emitted events, typed by the [`View`](crate::View) `V`.
    #[must_use]
    pub fn of_view<V: crate::View>(key: impl AsRef<str>) -> StreamRef {
        StreamRef::view(Name::of_static(V::NAME), key)
    }

    /// Where its events come from.
    #[must_use]
    pub fn origin(&self) -> &Origin {
        &self.origin
    }

    /// The name of the aggregate (or the view) whose stream it is.
    #[must_use]
    pub fn name(&self) -> &str {
        self.origin.name()
    }

    /// The instance's id (or the view's key).
    #[must_use]
    pub fn key(&self) -> &str {
        &self.key
    }

    pub(crate) fn key_arc(&self) -> Arc<str> {
        self.key.clone()
    }
}

impl fmt::Display for StreamRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.origin.name(), self.key)
    }
}

impl fmt::Debug for StreamRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl<A: crate::view::Source> From<&crate::aggregate::Ref<A>> for StreamRef {
    fn from(instance: &crate::aggregate::Ref<A>) -> Self {
        instance.stream()
    }
}

impl<A: crate::view::Source> From<crate::aggregate::Ref<A>> for StreamRef {
    fn from(instance: crate::aggregate::Ref<A>) -> Self {
        instance.stream()
    }
}
