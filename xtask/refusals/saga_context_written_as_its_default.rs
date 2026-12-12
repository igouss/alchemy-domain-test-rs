//! A saga whose run is started with no request context, declaring none written as the default.
use alchemy_domain_test::prelude::*;

/// Settles a payment.
#[derive(Debug, Saga)]
#[saga(input = String, context = ())]
struct Settle;

fn main() {}
