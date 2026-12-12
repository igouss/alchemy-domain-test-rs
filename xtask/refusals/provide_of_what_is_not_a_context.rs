//! A story given a value that is not a request context.
use alchemy_domain_test::prelude::*;

fn main() {
    let _ = Story::new().provide(5_u32);
}
