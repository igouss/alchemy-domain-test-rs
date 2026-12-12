//! Streams: an aggregate instance's events, or a view key's emitted events.

use super::Name;
use std::fmt;

/// Where a source's events come from: an aggregate's instances, or a view's
/// keys (the events it emits).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Origin {
    /// An aggregate's instances, by the aggregate's name.
    Aggregate(Name),
    /// A view's keys, whose events are the ones it emits, by the view's name.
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
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct StreamRef {
    origin: Origin,
    key: String,
}

impl StreamRef {
    /// The stream of one key of a source.
    pub fn new(origin: Origin, key: impl Into<String>) -> StreamRef {
        StreamRef { origin, key: key.into() }
    }

    /// An aggregate instance's stream.
    pub fn aggregate(aggregate: impl Into<Name>, id: impl Into<String>) -> StreamRef {
        StreamRef::new(Origin::Aggregate(aggregate.into()), id)
    }

    /// One view key's emitted events.
    pub fn view(view: impl Into<Name>, key: impl Into<String>) -> StreamRef {
        StreamRef::new(Origin::View(view.into()), key)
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
