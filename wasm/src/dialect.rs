//! Reports as upstream writes them.

use crate::js;
use crate::shapes;
use crate::value::JsVal;
use alchemy_domain_test::aggregate::CommandIdReused;
use alchemy_domain_test::dynamic::{Dialect, Ended, Fault, RustDialect, Term, Val};
use std::fmt::Debug;

/// Upstream's report dialect. The binding's values (`JsVal`, and the
/// `JsCommand` that carries one) write upstream's `show` as `{:?}` and its
/// `brief` as `{:#?}`; this dialect picks the one each place of a report
/// wants, and names the steps as upstream's `Story` does. A reused command
/// id is upstream's `CommandIdReused`, as a host's `send` answers it.
pub struct Upstream;

impl Dialect for Upstream {
    fn reused(&self, reused: &CommandIdReused) -> Result<Val, Fault> {
        JsVal::from_js(&shapes::reused(reused.clone()))
            .map(Val::new)
            .map_err(js::fault)
    }

    fn show(&self, value: &dyn Debug) -> String {
        format!("{value:?}")
    }

    fn brief(&self, value: &dyn Debug) -> String {
        format!("{value:#?}")
    }

    fn list(&self, shown: &[String]) -> String {
        format!("[{}]", shown.join(","))
    }

    fn group(&self, term: Term, shown: &[String]) -> String {
        format!("{}({})", self.term(term), shown.join(","))
    }

    fn ended(&self, ended: Ended<'_>) -> String {
        match ended {
            Ended::Returned(value) => {
                format!("{{\"_tag\":\"Success\",\"value\":{}}}", self.show(value))
            }
            Ended::Failed(error) => {
                format!("{{\"_tag\":\"Failure\",\"error\":{}}}", self.show(error))
            }
            Ended::Died => "{\"_tag\":\"Died\"}".to_string(),
        }
    }

    fn term(&self, term: Term) -> &'static str {
        match term {
            Term::AnyOrder => "anyOrder",
            Term::InOrder => "inOrder",
            Term::AnyOrderBrief => "any",
            Term::InOrderBrief => "in",
            Term::AnyOrderStep => "Story.anyOrder(...)",
            Term::Groups => "anyOrder/inOrder",
            Term::ThenNothing => "then(ref)",
            Term::CallAs => "call(\"<tag>\", ...)",
            // A term this binding does not know yet: the crate's own.
            other => RustDialect.term(other),
        }
    }
}
