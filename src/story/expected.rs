use crate::dynamic::Val;
use crate::runtime::{Instance, Recorded};
use std::collections::HashSet;
use std::fmt::Debug;

use super::{Dialect, Term};

/// What `then` takes: an event, or a group of events built by [`any_order`] or [`in_order`].
/// See [the module's example](mod@crate::story#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expected<E> {
    /// One event, expected at its place.
    Event(E),
    /// Events and groups that commit in any order among themselves ([`any_order`]).
    AnyOrder(Vec<Expected<E>>),
    /// Events and groups that commit in the order listed ([`in_order`]).
    InOrder(Vec<Expected<E>>),
}

impl<E> Expected<E> {
    pub(crate) fn map<U>(self, lower: &mut impl FnMut(E) -> U) -> Expected<U> {
        match self {
            Expected::Event(event) => Expected::Event(lower(event)),
            Expected::AnyOrder(items) => {
                Expected::AnyOrder(items.into_iter().map(|item| item.map(lower)).collect())
            }
            Expected::InOrder(items) => {
                Expected::InOrder(items.into_iter().map(|item| item.map(lower)).collect())
            }
        }
    }
}

impl<E> From<E> for Expected<E> {
    fn from(event: E) -> Self {
        Expected::Event(event)
    }
}

/// What `then`, [`any_order`] and [`in_order`] take: events and groups, in
/// an array or a `Vec` when they are of one type, or in a tuple when they
/// are not, as upstream writes `then(ref, [anyOrder(...), new Recorded()])`:
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::story::any_order;
/// # use bank_domain::*;
/// # use alchemy_domain_test::DefinitionError;
/// #[story]
/// fn main() -> Result<(), DefinitionError> {
///     let a1 = Account::at("a-1");
///     Story::new()
///         .given(&a1, [AccountEvent::AccountOpened { customer_id: "sam", owner: "sam", tax_id: "tax-sam" }])
///         .provide(CurrentActor::Customer("sam"))
///         .when(DepositMoney { account_id: "a-1", amount: 100 })
///         .when(DepositMoney { account_id: "a-1", amount: 50 })
///         .then(
///             &a1,
///             (
///                 any_order([AccountEvent::MoneyDeposited { amount: 100, balance_after: 100 }]),
///                 AccountEvent::MoneyDeposited { amount: 50, balance_after: 150 },
///             ),
///         )
///         .check_on(&InMemory::new(bank()?));
///     Ok(())
/// }
/// ```
pub trait IntoExpected<E> {
    /// The events and groups, in order.
    fn into_expected(self) -> Vec<Expected<E>>;
}

impl<E, T: Into<Expected<E>>, const N: usize> IntoExpected<E> for [T; N] {
    fn into_expected(self) -> Vec<Expected<E>> {
        self.into_iter().map(Into::into).collect()
    }
}

impl<E, T: Into<Expected<E>>> IntoExpected<E> for Vec<T> {
    fn into_expected(self) -> Vec<Expected<E>> {
        self.into_iter().map(Into::into).collect()
    }
}

macro_rules! tuples {
    ($($item:ident $at:tt)+) => {
        impl<T, $($item: Into<Expected<T>>),+> IntoExpected<T> for ($($item,)+) {
            fn into_expected(self) -> Vec<Expected<T>> {
                vec![$(self.$at.into()),+]
            }
        }
    };
}

tuples!(A 0);
tuples!(A 0 B 1);
tuples!(A 0 B 1 C 2);
tuples!(A 0 B 1 C 2 D 3);
tuples!(A 0 B 1 C 2 D 3 E 4);
tuples!(A 0 B 1 C 2 D 3 E 4 F 5);
tuples!(A 0 B 1 C 2 D 3 E 4 F 5 G 6);
tuples!(A 0 B 1 C 2 D 3 E 4 F 5 G 6 H 7);

/// These events commit in any order: the same events, with the same payloads
/// and as many of each, consumed once each. A group inside it keeps its own
/// order, and its events may interleave with the others.
/// See [the module's example](mod@crate::story#examples).
#[must_use]
pub fn any_order<E>(items: impl IntoExpected<E>) -> Expected<E> {
    Expected::AnyOrder(items.into_expected())
}

/// These events commit in this order. Inside [`any_order`], the others may
/// commit between them; `then` is already in order at the top.
/// See [the module's example](mod@crate::story#examples).
#[must_use]
pub fn in_order<E>(items: impl IntoExpected<E>) -> Expected<E> {
    Expected::InOrder(items.into_expected())
}

/// One expected event, and the indexes of the events that must commit before it.
struct Leaf<'a, E> {
    event: &'a E,
    after: Vec<usize>,
}

/// Flatten expected events and groups into leaves with their precedences: in
/// order, every event of an item comes after every event of the items before it.
fn leaves_of<E>(items: &[Expected<E>]) -> Vec<Leaf<'_, E>> {
    fn walk<'a, E>(
        item: &'a Expected<E>,
        before: &[usize],
        leaves: &mut Vec<Leaf<'a, E>>,
    ) -> Vec<usize> {
        match item {
            Expected::Event(event) => {
                leaves.push(Leaf { event, after: before.to_vec() });
                vec![leaves.len() - 1]
            }
            Expected::AnyOrder(items) => {
                items.iter().flat_map(|child| walk(child, before, leaves)).collect()
            }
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
fn matches_ordered(leaves: &[Leaf<'_, Val>], actual: &[Recorded]) -> bool {
    fn go(
        leaves: &[Leaf<'_, Val>],
        equiv_prev: &[Option<usize>],
        actual: &[Recorded],
        used: &mut [bool],
        dead: &mut HashSet<Box<[bool]>>,
    ) -> bool {
        let Some((next, rest)) = actual.split_first() else {
            return true;
        };
        if !dead.insert(Box::from(&*used)) {
            return false;
        }
        for i in 0..leaves.len() {
            if used[i] || *leaves[i].event != next.event {
                continue;
            }
            if equiv_prev[i].is_some_and(|prev| !used[prev]) {
                continue;
            }
            if !leaves[i].after.iter().all(|&j| used[j]) {
                continue;
            }
            used[i] = true;
            if go(leaves, equiv_prev, rest, used, dead) {
                return true;
            }
            used[i] = false;
        }
        false
    }
    if actual.len() != leaves.len() {
        return false;
    }
    let mut dependents: Vec<Vec<usize>> = vec![Vec::new(); leaves.len()];
    for (idx, leaf) in leaves.iter().enumerate() {
        for &dep in &leaf.after {
            dependents[dep].push(idx);
        }
    }
    let equiv_prev: Vec<Option<usize>> = (0..leaves.len())
        .map(|i| {
            (0..i).rev().find(|&j| {
                *leaves[j].event == *leaves[i].event
                    && leaves[j].after == leaves[i].after
                    && dependents[j] == dependents[i]
            })
        })
        .collect();
    go(leaves, &equiv_prev, actual, &mut vec![false; leaves.len()], &mut HashSet::new())
}

fn collect_events<'a, E>(items: &'a [Expected<E>], out: &mut Vec<&'a E>) {
    for item in items {
        match item {
            Expected::Event(event) => out.push(event),
            Expected::AnyOrder(inner) | Expected::InOrder(inner) => collect_events(inner, out),
        }
    }
}

/// Multiset equality without order constraints: each actual event consumes one equal expected event.
fn matches_unordered(expected: &[&Val], actual: &[Recorded]) -> bool {
    if expected.len() != actual.len() {
        return false;
    }
    let mut used = vec![false; expected.len()];
    for recorded in actual {
        let Some(at) = (0..expected.len()).find(|&i| !used[i] && *expected[i] == recorded.event)
        else {
            return false;
        };
        used[at] = true;
    }
    true
}

fn next_events(stream: Option<&Instance>, from: usize, count: usize) -> Option<&[Recorded]> {
    let events = stream.map_or(&[][..], |stream| stream.events.as_slice());
    let start = from.min(events.len());
    events.get(start..start.checked_add(count)?)
}

/// Expected events and groups for a failure message: `[Opened, any_order(Recorded, Admitted)]`.
pub(super) fn show_expected(dialect: &dyn Dialect, items: &[Expected<Val>]) -> String {
    dialect.list(&show_items(dialect, items))
}

fn show_items(dialect: &dyn Dialect, items: &[Expected<Val>]) -> Vec<String> {
    items
        .iter()
        .map(|item| match item {
            Expected::Event(event) => dialect.show(event),
            Expected::AnyOrder(items) => dialect.group(Term::AnyOrder, &show_items(dialect, items)),
            Expected::InOrder(items) => dialect.group(Term::InOrder, &show_items(dialect, items)),
        })
        .collect()
}

/// Expected events and groups on one line of the step list: `Opened, any_order(Recorded, Admitted)`.
pub(super) fn brief_expected(dialect: &dyn Dialect, items: &[Expected<Val>]) -> String {
    let mut out = String::new();
    write_brief_expected(&mut out, dialect, items);
    out
}

fn write_brief_expected(out: &mut String, dialect: &dyn Dialect, items: &[Expected<Val>]) {
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        match item {
            Expected::Event(event) => out.push_str(&dialect.brief(event)),
            Expected::AnyOrder(items) => {
                out.push_str(dialect.term(Term::AnyOrderBrief));
                out.push('(');
                write_brief_expected(out, dialect, items);
                out.push(')');
            }
            Expected::InOrder(items) => {
                out.push_str(dialect.term(Term::InOrderBrief));
                out.push('(');
                write_brief_expected(out, dialect, items);
                out.push(')');
            }
        }
    }
}

/// What a `then` expects of a stream: events as the model keeps them,
/// each equal to the one it stands for.
pub(crate) struct ExpectedEvents(pub(super) Vec<Expected<Val>>);

impl ExpectedEvents {
    /// Nothing is expected, not even an empty group.
    pub(super) fn is_nothing(&self) -> bool {
        self.0.is_empty()
    }
    pub(super) fn count(&self) -> usize {
        fn count_in<E>(items: &[Expected<E>]) -> usize {
            items
                .iter()
                .map(|item| match item {
                    Expected::Event(_) => 1,
                    Expected::AnyOrder(inner) | Expected::InOrder(inner) => count_in(inner),
                })
                .sum()
        }
        count_in(&self.0)
    }
    pub(super) fn ungrouped(&self) -> Option<Vec<&Val>> {
        (self.0.iter())
            .map(|item| match item {
                Expected::Event(event) => Some(event),
                Expected::AnyOrder(_) | Expected::InOrder(_) => None,
            })
            .collect()
    }
    pub(super) fn show(&self, dialect: &dyn Dialect) -> String {
        show_expected(dialect, &self.0)
    }
    pub(super) fn brief(&self, dialect: &dyn Dialect) -> String {
        brief_expected(dialect, &self.0)
    }
    /// Whether the stream's next events, from the one at `from`, are the expected ones in order.
    pub(super) fn matches_ordered(&self, stream: Option<&Instance>, from: usize) -> bool {
        let leaves = leaves_of(&self.0);
        next_events(stream, from, leaves.len())
            .is_some_and(|actual| matches_ordered(&leaves, actual))
    }

    /// Whether the stream's next events, from the one at `from`, are the expected multiset in any order.
    pub(super) fn matches_unordered(&self, stream: Option<&Instance>, from: usize) -> bool {
        let mut expected = Vec::new();
        collect_events(&self.0, &mut expected);
        next_events(stream, from, expected.len())
            .is_some_and(|actual| matches_unordered(&expected, actual))
    }
}
