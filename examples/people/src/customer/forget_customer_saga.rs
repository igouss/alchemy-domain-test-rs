use alchemy_domain_test::Effects;
use alchemy_domain_test::saga::{Executes, Saga};
use std::convert::Infallible;

/// Forgets a customer: shreds their key, so nothing sealed for them opens
/// again, in the model or in any copy of its events.
#[derive(Debug, Saga)]
pub struct ForgetCustomer;

impl Executes<ForgetCustomer> for ForgetCustomer {
    async fn run(&self, cx: Effects, customer_id: String, (): ()) -> Result<(), Infallible> {
        cx.shred(&customer_id).await;
        Ok(())
    }
}
