//! A story that starts a saga whose run declares a request context the story does not carry.
use alchemy_domain_test::prelude::*;
use bank_domain::CurrentActor;

/// Settles what an actor asks to settle.
#[derive(Debug, Saga)]
#[saga(context = CurrentActor)]
struct Settle;

#[story]
fn main() {
    let _ = Story::new().start(Settle, "s-1", ());
}
