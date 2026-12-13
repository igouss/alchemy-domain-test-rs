use crate::aggregate::CommandIdReused;
use crate::dynamic::{Fault, Val};

/// How a story's report writes the model's values it shows and names the
/// steps it suggests, and how the language writes the one value the library
/// makes that a story compares (a command id reused). Every method has a
/// default, the Rust one: values as `{:?}`, steps by this crate's names. A
/// binding that runs stories written in another language gives its own, so
/// a report reads as that language's framework writes it: see
/// [`Story::dialect`](crate::story::Story::dialect). What a report shows
/// that is not one of the model's values (a Rust pattern a check matches,
/// a service a story provides) is written as its `Debug`.
pub(crate) trait Dialect: 'static {
    /// A value on the `expected` and `actual` lines of a failure.
    fn show(&self, value: &Val) -> String {
        format!("{value:?}")
    }

    /// A value on one line of the step list, or in a one-line summary.
    fn brief(&self, value: &Val) -> String {
        format!("{value:?}")
    }

    /// Values in a row on an `expected` or `actual` line, each already shown.
    fn list(&self, shown: &[String]) -> String {
        format!("[{}]", shown.join(", "))
    }

    /// A group of expected events on an `expected` line: its term
    /// ([`Term::AnyOrder`] or [`Term::InOrder`]) around its items, each already shown.
    fn group(&self, term: Term, shown: &[String]) -> String {
        format!("{}({})", self.term(term), shown.join(", "))
    }

    /// How a real call ended, as a `returned`, `failed` or `died` step compares it.
    fn ended(&self, ended: Ended<'_>) -> String {
        match ended {
            Ended::Returned(value) => format!("Ok({})", self.show(value)),
            Ended::Failed(error) => format!("Err({})", self.show(error)),
            Ended::Died => "Died".to_string(),
        }
    }

    /// A command sent under an id another command was sent under before
    /// (upstream's `CommandIdReused`), as the story's language writes the
    /// rejection: what a `rejected` step compares and the report shows.
    ///
    /// # Errors
    /// A [`Fault`] of the binding's, when it cannot make the value: the
    /// step fails with it.
    fn reused(&self, reused: &CommandIdReused) -> Result<Val, Fault> {
        Ok(Val::new(reused.clone()))
    }

    /// What the report calls one of the things a story is written with.
    fn term(&self, term: Term) -> &'static str {
        match term {
            Term::AnyOrder | Term::AnyOrderBrief => "any_order",
            Term::InOrder | Term::InOrderBrief => "in_order",
            Term::AnyOrderStep => "any_order(...)",
            Term::Groups => "any_order/in_order",
            Term::ThenNothing => "then_nothing(ref)",
            Term::CallAs => "call_as(\"<tag>\", ...)",
        }
    }
}

/// How a real call ended, for [`Dialect::ended`].
#[derive(Debug, Clone, Copy)]
pub(crate) enum Ended<'a> {
    /// It returned this output: the operation's `Output`.
    Returned(&'a Val),
    /// It failed with this error the operation declares.
    Failed(&'a Val),
    /// It died with a defect, whatever its text.
    Died,
}

/// The things a report names, for [`Dialect::term`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Term {
    /// A group of events in any order, on an `expected` line.
    AnyOrder,
    /// A group of events in order, on an `expected` line.
    InOrder,
    /// A group of events in any order, in the step list.
    AnyOrderBrief,
    /// A group of events in order, in the step list.
    InOrderBrief,
    /// The step a hint suggests for events whose order the model does not define.
    AnyOrderStep,
    /// Both kinds of group, as one name.
    Groups,
    /// The step that asserts nothing new was committed.
    ThenNothing,
    /// The step that names a call so a later step can answer or assert exactly it.
    CallAs,
}

/// The Rust dialect, a story's own: every default of [`Dialect`].
#[derive(Debug)]
pub(crate) struct RustDialect;
impl Dialect for RustDialect {}
