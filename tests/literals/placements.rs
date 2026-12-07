//! Where `#[story]` stands: on a fn before or after `#[test]`, one that
//! returns a `Result` or panics as expected, a helper, an impl and an
//! inline module.

use alchemy_domain_test::prelude::*;

#[derive(Debug, PartialEq)]
struct Named {
    name: String,
    x: i64,
}

#[derive(Debug, PartialEq)]
struct Id(String);

#[story]
impl Id {
    fn sam() -> Id {
        Self("sam")
    }
}

#[story]
fn helper() -> Named {
    Named { name: "helper", x: 3 }
}

#[test]
fn a_helper_and_an_impl() {
    assert_eq!(Id::sam(), Id("sam".to_owned()));
    assert_eq!(helper(), Named { name: "helper".to_owned(), x: 3 });
}

#[story]
#[test]
fn story_before_test() {
    assert_eq!(Named { name: "before", x: 4 }.x, 4);
}

#[test]
#[story]
fn returns_a_result() -> Result<(), String> {
    let named = Named { name: "result", x: 5 };
    (named.x == 5).then_some(()).ok_or(named.name)
}

#[test]
#[should_panic(expected = "boom")]
#[story]
fn composes_with_should_panic() {
    let named = Named { name: "boom", x: 6 };
    panic!("{}", named.name);
}

#[story]
mod inline {
    use super::Named;

    #[test]
    fn in_an_inline_module() {
        assert_eq!(Named { name: "module", x: 1 }.name, "module");
    }
}
