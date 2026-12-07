//! Reports as upstream writes them.

use crate::js;
use crate::shapes;
use crate::value::JsVal;
use alchemy_domain_test::aggregate::CommandIdReused;
use alchemy_domain_test::dynamic::{Dialect, Ended, Fault, Term, Val};

/// Upstream's report dialect: values as upstream's `show` (JSON) on a
/// failure's `expected` and `actual` lines and as its `brief` on one line,
/// and steps named as upstream's `Story` names them. A reused command id is
/// upstream's `CommandIdReused`, as a host's `send` answers it.
pub struct Upstream;

impl Dialect for Upstream {
    fn reused(&self, reused: &CommandIdReused) -> Result<Val, Fault> {
        JsVal::from_js(&shapes::reused(reused.clone()))
            .map(Val::new)
            .map_err(js::fault)
    }

    fn show(&self, value: &Val) -> String {
        match value.downcast_ref::<JsVal>() {
            Some(value) => value.show().to_string(),
            None => format!("{value:?}"),
        }
    }

    fn brief(&self, value: &Val) -> String {
        match value.downcast_ref::<JsVal>() {
            Some(value) => value.brief().to_string(),
            None => format!("{value:?}"),
        }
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
        }
    }
}
