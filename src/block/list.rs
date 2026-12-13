//! A list of types a block declares, as a tuple (a view's `Sources`, a
//! projection's `Writes`): `()` for none, or up to twelve, each taken in
//! turn by what collects them.

/// What collects the types of a list, one at a time: a view's sources, the
/// streams a projection writes.
pub(crate) trait Takes<T> {
    fn take(&mut self);
}

/// A list of types, each of which `C` takes, in order.
pub(crate) trait List<C> {
    fn list(into: &mut C);
}

impl<C> List<C> for () {
    fn list(_: &mut C) {}
}

macro_rules! tuples {
    ($($t:ident)+) => {
        impl<C: $(Takes<$t> +)+, $($t),+> List<C> for ($($t,)+) {
            fn list(into: &mut C) {
                $(<C as Takes<$t>>::take(into);)+
            }
        }
    };
}

tuples!(T1);
tuples!(T1 T2);
tuples!(T1 T2 T3);
tuples!(T1 T2 T3 T4);
tuples!(T1 T2 T3 T4 T5);
tuples!(T1 T2 T3 T4 T5 T6);
tuples!(T1 T2 T3 T4 T5 T6 T7);
tuples!(T1 T2 T3 T4 T5 T6 T7 T8);
tuples!(T1 T2 T3 T4 T5 T6 T7 T8 T9);
tuples!(T1 T2 T3 T4 T5 T6 T7 T8 T9 T10);
tuples!(T1 T2 T3 T4 T5 T6 T7 T8 T9 T10 T11);
tuples!(T1 T2 T3 T4 T5 T6 T7 T8 T9 T10 T11 T12);
