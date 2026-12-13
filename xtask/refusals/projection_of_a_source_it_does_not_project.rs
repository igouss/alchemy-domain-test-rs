//! A projection whose sources list one it does not project.
use alchemy_domain_test::Model;
use alchemy_domain_test::projection::Projection;
use bank_domain::Account;

#[derive(Debug, Projection)]
#[projection(sources(Account))]
struct Tally;

fn main() {
    let _ = Model::builder("Bank").aggregate(Account).projection(|_| Tally);
}
