use alchemy_domain_test::{Int, Message};

/// The reply of the commands that move money.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct Balance {
    /// What the account holds once the command applied, in cents.
    pub balance: Int,
}
