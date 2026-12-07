use alchemy_domain_test::prelude::*;

/// Forgets a customer: shreds their key, so nothing sealed for them opens
/// again, in the model or in any copy of its events.
#[derive(Debug)]
pub struct ForgetCustomer;

impl Saga for ForgetCustomer {
    const NAME: &'static str = "ForgetCustomer";
    type Input = ();
    type Output = ();
    type Rejection = Never;
}

impl Executes<ForgetCustomer> for ForgetCustomer {
    async fn run(&self, cx: Effects, customer_id: String, (): ()) -> Result<(), Never> {
        cx.shred(&customer_id).await;
        Ok(())
    }
}
