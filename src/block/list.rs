//! The lists of types a block declares, as tuples (a view's `Sources`, a
//! projection's `Writes`): `()` for none, or up to twelve.

/// Invokes `$list!` for `()` and each tuple of up to twelve, given the
/// names of its types: a list trait's impls, each of which bounds every type
/// of its tuple on its own, so a type the list may not hold is refused by name.
macro_rules! tuples {
    ($list:ident) => {
        $list!();
        $list!(T1);
        $list!(T1 T2);
        $list!(T1 T2 T3);
        $list!(T1 T2 T3 T4);
        $list!(T1 T2 T3 T4 T5);
        $list!(T1 T2 T3 T4 T5 T6);
        $list!(T1 T2 T3 T4 T5 T6 T7);
        $list!(T1 T2 T3 T4 T5 T6 T7 T8);
        $list!(T1 T2 T3 T4 T5 T6 T7 T8 T9);
        $list!(T1 T2 T3 T4 T5 T6 T7 T8 T9 T10);
        $list!(T1 T2 T3 T4 T5 T6 T7 T8 T9 T10 T11);
        $list!(T1 T2 T3 T4 T5 T6 T7 T8 T9 T10 T11 T12);
    };
}

pub(crate) use tuples;
