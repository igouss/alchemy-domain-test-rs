use crate::domain::Aggregate;
use crate::runtime::{AnyStream, Stream};
use std::collections::HashSet;
use std::fmt::Debug;

/// What `then` takes: an event, or a group of events built by [`any_order`] or [`in_order`].
#[derive(Clone, Debug)]
pub enum Expected<E> {
    Event(E),
    AnyOrder(Vec<Expected<E>>),
    InOrder(Vec<Expected<E>>),
}

impl<E> From<E> for Expected<E> {
    fn from(event: E) -> Self {
        Expected::Event(event)
    }
}

/// These events commit in any order: the same events, with the same payloads
/// and as many of each, consumed once each. A group inside it keeps its own
/// order, and its events may interleave with the others.
pub fn any_order<E, I>(items: I) -> Expected<E>
where
    I: IntoIterator,
    I::Item: Into<Expected<E>>,
{
    Expected::AnyOrder(items.into_iter().map(Into::into).collect())
}

/// These events commit in this order. Inside [`any_order`], the others may
/// commit between them; `then` is already in order at the top.
pub fn in_order<E, I>(items: I) -> Expected<E>
where
    I: IntoIterator,
    I::Item: Into<Expected<E>>,
{
    Expected::InOrder(items.into_iter().map(Into::into).collect())
}

/// One expected event, and the indexes of the events that must commit before it.
pub(super) struct Leaf<'a, E> {
    pub(super) event: &'a E,
    pub(super) after: Vec<usize>,
}

/// Flatten expected events and groups into leaves with their precedences: in
/// order, every event of an item comes after every event of the items before it.
pub(super) fn leaves_of<E>(items: &[Expected<E>]) -> Vec<Leaf<'_, E>> {
    fn walk<'a, E>(
        item: &'a Expected<E>,
        before: &[usize],
        leaves: &mut Vec<Leaf<'a, E>>,
    ) -> Vec<usize> {
        match item {
            Expected::Event(event) => {
                leaves.push(Leaf {
                    event,
                    after: before.to_vec(),
                });
                vec![leaves.len() - 1]
            }
            Expected::AnyOrder(items) => items
                .iter()
                .flat_map(|child| walk(child, before, leaves))
                .collect(),
            Expected::InOrder(items) => walk_in_order(items, before, leaves),
        }
    }
    fn walk_in_order<'a, E>(
        items: &'a [Expected<E>],
        before: &[usize],
        leaves: &mut Vec<Leaf<'a, E>>,
    ) -> Vec<usize> {
        let mut last: Option<Vec<usize>> = None;
        for child in items {
            let own = walk(child, last.as_deref().unwrap_or(before), leaves);
            // An empty group adds no constraint.
            if !own.is_empty() {
                last = Some(own);
            }
        }
        last.unwrap_or_default()
    }
    let mut leaves = Vec::new();
    walk_in_order(items, &[], &mut leaves);
    leaves
}

/// Whether `actual` satisfies the leaves: each event equals one leaf whose
/// predecessors already matched. Backtracks over equal leaves.
pub(super) fn matches_order<E: PartialEq>(
    leaves: &[Leaf<'_, E>],
    actual: &[E],
    ordered: bool,
) -> bool {
    fn go<E: PartialEq>(
        leaves: &[Leaf<'_, E>],
        actual: &[E],
        used: &mut Vec<bool>,
        dead: &mut HashSet<Vec<bool>>,
        ordered: bool,
    ) -> bool {
        let Some((next, rest)) = actual.split_first() else {
            return true;
        };
        if dead.contains(used) {
            return false;
        }
        for i in 0..leaves.len() {
            if used[i] || leaves[i].event != next {
                continue;
            }
            if ordered && !leaves[i].after.iter().all(|j| used[*j]) {
                continue;
            }
            used[i] = true;
            if go(leaves, rest, used, dead, ordered) {
                return true;
            }
            used[i] = false;
        }
        dead.insert(used.clone());
        false
    }
    actual.len() == leaves.len()
        && go(
            leaves,
            actual,
            &mut vec![false; leaves.len()],
            &mut HashSet::new(),
            ordered,
        )
}

/// Expected events and groups on one line: `Opened, any_order(Recorded, Admitted)`.
pub(super) fn show_expected<E: Debug>(items: &[Expected<E>]) -> String {
    items
        .iter()
        .map(|item| match item {
            Expected::Event(event) => format!("{event:?}"),
            Expected::AnyOrder(items) => format!("any_order({})", show_expected(items)),
            Expected::InOrder(items) => format!("in_order({})", show_expected(items)),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// What a `then` expects of a stream, for the runner that does not know its aggregate.
pub(super) trait ExpectedEvents {
    /// Nothing is expected, not even an empty group.
    fn is_nothing(&self) -> bool;
    /// How many events are expected.
    fn count(&self) -> usize;
    fn show(&self) -> String;
    /// Whether the stream's next events, from the one at `from`, are the expected ones.
    fn matches(&self, stream: Option<&dyn AnyStream>, from: usize, ordered: bool) -> bool;
}

pub(super) struct Then<A: Aggregate>(pub(super) Vec<Expected<A::Event>>);

impl<A: Aggregate> ExpectedEvents for Then<A> {
    fn is_nothing(&self) -> bool {
        self.0.is_empty()
    }
    fn count(&self) -> usize {
        leaves_of(&self.0).len()
    }
    fn show(&self) -> String {
        show_expected(&self.0)
    }
    fn matches(&self, stream: Option<&dyn AnyStream>, from: usize, ordered: bool) -> bool {
        let leaves = leaves_of(&self.0);
        let events: &[A::Event] = stream
            .and_then(|stream| stream.as_any().downcast_ref::<Stream<A>>())
            .map_or(&[], |stream| &stream.events);
        let rest = &events[from.min(events.len())..];
        matches_order(&leaves, &rest[..leaves.len().min(rest.len())], ordered)
    }
}
