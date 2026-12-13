use alchemy_domain_test::Str;
use alchemy_domain_test::vault::Sealed;

/// A customer's postal address, sealed under the customer's own key: shredding
/// that key is all it takes to forget it (upstream's `Address`).
pub type Address = Sealed<Str>;
