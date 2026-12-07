//! Rewrites and compactions: upstream's Rewrite.test.ts and Books.test.ts.
//! The helpers the topics share are here.

mod books;
mod compacting;
mod revisions;
mod rewriting;
mod stream_writes;

use alchemy_domain_test::prelude::*;
use bank_domain::*;

fn in_memory() -> InMemory {
    InMemory::new(bank()).stub::<Score>()
}

fn opened(owner: &str) -> AccountEvent {
    AccountEvent::AccountOpened {
        owner: owner.into(),
        tax_id: Redacted::new(format!("tax-{owner}").into()),
    }
}

#[story]
fn forget_sam() -> ForgetOwner {
    ForgetOwner { owner: "sam" }
}
