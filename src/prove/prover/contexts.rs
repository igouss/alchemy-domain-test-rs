//! The request contexts a command declares, as a prover makes them: each one symbolic.

use crate::context::{Context, RequestContext};
use crate::symbolic::Symbolic;

/// A `Context` whose every request context is [`Symbolic`]: what a
/// prover makes fresh for each command that declares it.
#[diagnostic::on_unimplemented(
    message = "the request contexts `{Self}` are not all `Symbolic`",
    note = "a proof sends each command with any value of each request context it declares: derive `Symbolic` for each"
)]
pub trait SymbolicContext: Context + Sized {
    /// Hand each request context to `visitor`, in the order declared.
    fn each<V: EachSymbolicContext>(visitor: &mut V);

    /// Each request context, made by `make`, in the order declared.
    fn fresh(make: &mut impl MakeContext) -> Self;
}

/// What a [`SymbolicContext`] hands each of its request contexts to.
pub trait EachSymbolicContext {
    /// Take `T`, the next request context declared, in the order declared.
    fn context<T: RequestContext + Symbolic>(&mut self);
}

/// What makes each request context of a [`SymbolicContext`] fresh.
pub trait MakeContext {
    /// A value of `T` to send a command with: a prover makes a fresh symbolic one.
    fn make<T: RequestContext + Symbolic>(&mut self) -> T;
}

impl SymbolicContext for () {
    fn each<V: EachSymbolicContext>(_: &mut V) {}

    fn fresh(_: &mut impl MakeContext) {}
}

impl<T: RequestContext + Symbolic> SymbolicContext for T {
    fn each<V: EachSymbolicContext>(visitor: &mut V) {
        visitor.context::<T>();
    }

    fn fresh(make: &mut impl MakeContext) -> T {
        make.make()
    }
}

macro_rules! tuple_symbolic_context {
    ($($t:ident),+) => {
        impl<$($t: RequestContext + Symbolic),+> SymbolicContext for ($($t,)+) {
            fn each<V: EachSymbolicContext>(visitor: &mut V) {
                $(visitor.context::<$t>();)+
            }

            fn fresh(make: &mut impl MakeContext) -> Self {
                ($(make.make::<$t>(),)+)
            }
        }
    };
}

tuple_symbolic_context!(A, B);
tuple_symbolic_context!(A, B, C);
tuple_symbolic_context!(A, B, C, D);
