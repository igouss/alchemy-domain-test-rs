//! A projection declared `batches` that does not implement `Batches`.
use alchemy_domain_test::projection::{Projection, Projects};
use alchemy_domain_test::stream::StreamWrites;
use alchemy_domain_test::{Defect, Fold, Model};
use bank_domain::Account;

#[derive(Debug, Projection)]
#[projection(sources(Account), batches)]
struct Tally;

impl Projects<Account> for Tally {
    fn project(&mut self, _: &Fold<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
        Ok(())
    }
}

fn main() {
    let _ = Model::builder("Bank").aggregate(Account).projection_in_batches(10, |_| Tally);
}
