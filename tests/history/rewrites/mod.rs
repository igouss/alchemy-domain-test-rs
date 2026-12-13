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

use alchemy_domain_test::{InMemory, story};
use bank_domain::*;

fn in_memory() -> InMemory {
    InMemory::new(bank().unwrap()).stub::<Score>()
}

#[story]
fn forget_sam() -> ForgetOwner {
    ForgetOwner { customer_id: "sam" }
}
