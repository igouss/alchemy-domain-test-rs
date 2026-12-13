//! A projection whose writes list what is not a stream.
use alchemy_domain_test::Model;
use alchemy_domain_test::projection::Projection;
use bank_domain::Account;

#[derive(Debug, Projection)]
#[projection(writes(Account))]
struct Tally;

fn main() {
    let _ = Model::builder("Bank").aggregate(Account).projection(|_| Tally);
}
