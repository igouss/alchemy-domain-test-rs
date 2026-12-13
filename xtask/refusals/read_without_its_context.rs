//! A guarded view read by a story that carries nothing.
use alchemy_domain_test::Story;
use bank_domain::AccountSummary;

fn main() {
    let _ = Story::new().read_none(AccountSummary, "a-1");
}
