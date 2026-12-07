use crate::Cents;
use alchemy_domain_test::prelude::*;

/// The external payment processor: pay a settlement back.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Refund {
    pub settlement_id: Str,
    pub amount: Cents,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Refunded {
    pub refund_id: Str,
}

impl Operation for Refund {
    const SYSTEM: &'static str = "Payments";
    const NAME: &'static str = "refund";
    type Output = Refunded;
    type Error = Never;
}
