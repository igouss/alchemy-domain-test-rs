//! A rule as it is written: [`rule!`](crate::rule) keeps a closure's text beside it, for a lock
//! to keep (upstream's lock keeps each rule's source).

use std::borrow::Cow;

/// A rule as it is written: the closure, and its text. A lock keeps the
/// text, and a rule whose text changed fails against it.
/// [`rule!`](crate::rule) makes one of a closure; a model defined at run
/// time gives the text of its own function.
#[derive(Clone, Debug)]
pub struct Written<F> {
    pub(crate) source: Cow<'static, str>,
    pub(crate) holds: F,
}

impl<F> Written<F> {
    /// `holds`, written as `source`: what [`rule!`](crate::rule) makes of a closure.
    pub fn new(source: impl Into<Cow<'static, str>>, holds: F) -> Written<F> {
        Written { source: source.into(), holds }
    }

    /// The text it is written as.
    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The same text, over what `wrap` makes of the closure.
    pub(crate) fn map<G>(self, wrap: impl FnOnce(F) -> G) -> Written<G> {
        Written { source: self.source, holds: wrap(self.holds) }
    }
}

/// A rule written as a closure, with its text for a lock to keep: a model's
/// (`.invariant("NoNegativeCount", rule!(|world| ..))`), an aggregate's
/// (`Invariant::new("NeverOverdrawn", rule!(|account| ..))`, `Transition::new`) and a
/// decision's (`DecisionTransition::new`). It takes only a closure: a function's name is
/// not what it says, so a lock could not keep it.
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
