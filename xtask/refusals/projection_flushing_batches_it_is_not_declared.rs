//! A projection that implements `Batches` and is not declared `batches`.
use alchemy_domain_test::projection::{Batches, Projection, Projects};
use alchemy_domain_test::stream::StreamWrites;
use alchemy_domain_test::{Defect, Fold, Model};
use bank_domain::Account;

#[derive(Debug, Projection)]
#[projection(sources(Account))]
struct Tally;

impl Projects<Account> for Tally {
    fn project(&mut self, _: &Fold<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
        Ok(())
    }
}

impl Batches for Tally {
    fn flush(&mut self) -> Result<(), Defect> {
        Ok(())
    }
}

fn main() {
    let _ = Model::builder("Bank").aggregate(Account).projection_in_batches(10, |_| Tally);
}
