//! A model's rule as it is written: [`rule!`](crate::rule) keeps a closure's text beside it, for
//! a lock to keep (upstream's lock keeps each rule's source).

/// A rule of a model's, as it is written: the closure, and its text. A
/// lock keeps the text, and a rule whose text changed fails against it.
/// [`rule!`](crate::rule) makes one of a closure.
#[derive(Clone, Copy, Debug)]
pub struct Written<F> {
    pub(crate) source: &'static str,
    pub(crate) holds: F,
}

impl<F> Written<F> {
    /// `holds`, written as `source`: what [`rule!`](crate::rule) makes of a closure.
    pub const fn new(source: &'static str, holds: F) -> Written<F> {
        Written { source, holds }
    }

    /// The text it is written as.
    #[must_use]
    pub const fn source(&self) -> &'static str {
        self.source
    }

    /// The same text, over what `wrap` makes of the closure.
    pub(crate) fn map<G>(self, wrap: impl FnOnce(F) -> G) -> Written<G> {
        Written { source: self.source, holds: wrap(self.holds) }
    }
}

/// A rule of a model's, written as a closure, with its text for a lock to
/// keep: `.invariant("NoNegativeCount", rule!(|world| ..))`. It takes only a
/// closure: a function's name is not what it says, so a lock could not keep it.
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// let written = rule!(|count: &i64| *count >= 0);
/// assert_eq!(written.source(), "|count: &i64| *count >= 0");
/// ```
///
/// ```compile_fail
/// # use alchemy_domain_test::prelude::*;
/// fn non_negative(count: &i64) -> bool {
///     *count >= 0
/// }
/// let written = rule!(non_negative);
/// ```
#[macro_export]
macro_rules! rule {
    (@closure ($($holds:tt)+) | $($_args:tt)*) => {
        $crate::model::Written::new(::core::stringify!($($holds)+), $($holds)+)
    };
    (@closure ($($holds:tt)+) $($_other:tt)*) => {
        ::core::compile_error!("rule! takes a closure: a function's name is not what it says")
    };
    ($($holds:tt)+) => {
        $crate::rule!(@closure ($($holds)+) $($holds)+)
    };
}
