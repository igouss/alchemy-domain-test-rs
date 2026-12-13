//! A request context that is not a `Message`.
use alchemy_domain_test::RequestContext;

#[derive(Clone, Debug, PartialEq)]
struct Tenant(String);

impl RequestContext for Tenant {}

fn main() {}
