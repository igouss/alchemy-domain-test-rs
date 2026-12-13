//! A projection whose rewrites list a source it does not follow the rewrites of.
use alchemy_domain_test::Model;
use alchemy_domain_test::projection::Projection;
use bank_domain::Account;

#[derive(Debug, Projection)]
#[projection(rewrites(Account))]
struct Tally;

fn main() {
    let _ = Model::builder("Bank").aggregate(Account).projection(|_| Tally);
}
