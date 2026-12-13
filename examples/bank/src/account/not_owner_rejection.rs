use alchemy_domain_test::Message;

/// The account is not the reader's.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct NotOwner;
