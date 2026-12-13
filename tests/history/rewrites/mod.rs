//! Rewrites and compactions: upstream's Rewrite.test.ts and Books.test.ts.
//! The helpers the topics share are here.

mod books;
mod changes;
mod compacting;
mod deletes;
mod ids;
mod revisions;
mod rewriting;
mod stream_writes;

use alchemy_domain_test::{InMemory, Redacted, story};
use bank_domain::*;

fn in_memory() -> InMemory {
    InMemory::new(bank().unwrap()).stub::<Score>()
}

/// The account a customer opened, in their name: each customer's id is their name.
fn opened(owner: &str) -> AccountEvent {
    AccountEvent::AccountOpened {
        customer_id: owner.into(),
        owner: owner.into(),
        tax_id: Redacted::new(format!("tax-{owner}").into()),
    }
}

#[story]
fn forget_sam() -> ForgetOwner {
    ForgetOwner { customer_id: "sam" }
}
