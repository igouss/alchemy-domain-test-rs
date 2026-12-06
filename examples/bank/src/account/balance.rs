use alchemy_domain_test::prelude::*;

/// The reply of the commands that move money.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Balance {
    pub balance: Int,
}
