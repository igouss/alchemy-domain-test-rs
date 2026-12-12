//! Relations: rules about a few instances of a model's aggregates, one for
//! each aggregate a relation names (upstream's `Domain.Relation`). A
//! relation is held true of every choice of instances, no two the same,
//! whenever nothing is left to react, as the model's invariants are.

use crate::aggregate::{Aggregate, Ref};
use crate::block::Name;
use crate::dynamic::Related;
use std::any::TypeId;

/// One instance a typed relation is given: which one, and its state.
#[derive(Debug)]
pub struct Instance<'a, A: Aggregate> {
    /// Which instance: `A::at(id)`.
    pub at: Ref<A>,
    /// Its state after the commit the relation is checked at.
    pub state: &'a A::State,
}

impl<'a, A: Aggregate> Instance<'a, A> {
    /// Its id: `seat.id()`.
    #[must_use]
    pub fn id(&self) -> &str {
        self.at.id()
    }

    /// The instance a relation is given, when its state is `A`'s.
    fn of(related: &Related<'a>) -> Option<Instance<'a, A>> {
        Some(Instance {
            at: Ref::new(related.id),
            state: related.state.downcast_ref::<A::State>()?,
        })
    }
}

/// The aggregates a relation is about, one instance of each, in order:
/// `(Member, Seat)`. One aggregate can be named twice, for two instances of
/// it: `(Account, Account)`.
pub trait Over: sealed::Over + 'static {
    /// What the relation is given: one [`Instance`] of each aggregate.
    type Instances<'a>;
}

/// How a relation's aggregates reach the model it is checked on, and why no
/// other crate implements [`Over`] (the sealed-trait pattern).
pub(crate) mod sealed {
    use crate::block::Name;
    use crate::dynamic::Related;
    use std::any::TypeId;

    pub trait Over {
        /// Each aggregate, by its name and type.
        fn aggregates() -> Vec<(Name, Option<TypeId>)>;

        /// One choice of instances, typed: `None` where a state is not of its
        /// aggregate's type.
        fn instances<'a>(chosen: &[Related<'a>]) -> Option<<Self as super::Over>::Instances<'a>>
        where
            Self: super::Over;
    }
}

macro_rules! over {
    ($($aggregate:ident $at:tt),+) => {
        impl<$($aggregate: Aggregate),+> Over for ($($aggregate,)+) {
            type Instances<'a> = ($(Instance<'a, $aggregate>,)+);
        }

        impl<$($aggregate: Aggregate),+> sealed::Over for ($($aggregate,)+) {
            fn aggregates() -> Vec<(Name, Option<TypeId>)> {
                vec![$((
                    Name::of_static($aggregate::NAME),
                    Some(TypeId::of::<$aggregate>()),
                )),+]
            }

            fn instances<'a>(chosen: &[Related<'a>]) -> Option<<Self as Over>::Instances<'a>> {
                Some(($(Instance::<$aggregate>::of(chosen.get($at)?)?,)+))
            }
        }
    };
}

over!(A 0);
over!(A 0, B 1);
over!(A 0, B 1, C 2);
over!(A 0, B 1, C 2, D 3);
