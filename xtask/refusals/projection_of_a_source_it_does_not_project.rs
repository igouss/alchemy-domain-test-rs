//! A projection whose sources list one it projects and one it does not.
use alchemy_domain_test::projection::{Projection, Projects};
use alchemy_domain_test::stream::StreamWrites;
use alchemy_domain_test::view::Emitted;
use alchemy_domain_test::{Defect, Fold, Model};
use bank_domain::{Account, LargeMovements};

#[derive(Debug, Projection)]
#[projection(sources(Account, Emitted<LargeMovements>))]
struct Tally;

impl Projects<Account> for Tally {
    fn project(&mut self, _: &Fold<'_, Account>, _: &mut StreamWrites) -> Result<(), Defect> {
        Ok(())
    }
}

fn main() {
    let _ = Model::builder("Bank").aggregate(Account).view(LargeMovements).projection(|_| Tally);
}
