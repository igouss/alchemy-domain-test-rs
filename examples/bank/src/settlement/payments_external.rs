use crate::Cents;
use alchemy_domain_test::Message;
use alchemy_domain_test::saga::Operation;
use std::convert::Infallible;

/// The external payment processor: pay a settlement back.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Refund {
    /// The processor's id of the settlement to pay back.
    pub settlement_id: String,
    /// How much to pay back, in cents: what settled.
    pub amount: Cents,
}

/// The processor paid the settlement back.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Refunded {
    /// The processor's id of the refund.
    pub refund_id: String,
}

impl Operation for Refund {
    const SYSTEM: &'static str = "Payments";
    const NAME: &'static str = "refund";
    type Output = Refunded;
    type Error = Infallible;
}
