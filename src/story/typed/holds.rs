//! A story's `holds` step: a named check of what the system holds, which
//! reads it through its queries, as a driver verification's invariant does.

use crate::story::{Probe, Story, Violation};

impl<R, L, X> Story<R, L, X> {
    /// The system holds `check` now: an `async` closure (or `async fn`)
    /// that asks queries through a [`Probe`] and says why not with a
    /// [`Violation`]. A query it asks that dies fails the step, whatever the
    /// check says. The same check is a driver verification's
    /// [`invariant`](crate::verify::Verify::invariant), whose
    /// counterexample ends with this step:
    ///
    /// ```
    /// # use alchemy_domain_test::prelude::*;
    /// # use alchemy_domain_test::story::{Probe, Violation};
    /// # use bank_domain::*;
    /// # use alchemy_domain_test::model::DefinitionError;
    /// #[story]
    /// async fn a_total_is_never_negative(probe: &mut Probe<'_>) -> Result<(), Violation> {
    ///     let total = probe.query(AccountTotal, ForAccount { account: "a-1" }).await?;
    ///     if total.total < 0 {
    ///         return Err(Violation::new(format!("the total is {:?}", total.total)));
    ///     }
    ///     Ok(())
    /// }
    ///
    /// #[story]
    /// fn main() -> Result<(), DefinitionError> {
    ///     Story::new()
    ///         .provide(CurrentActor::Customer("sam"))
    ///         .when(OpenAccount { account_id: "a-1", owner: "sam", tax_id: "tax-sam" })
    ///         .when(DepositMoney { account_id: "a-1", amount: 100 })
    ///         .holds("ATotalIsNeverNegative", a_total_is_never_negative)
    ///         .check_on(&InMemory::new(bank()?));
    ///     Ok(())
    /// }
    /// ```
    pub fn holds(
        self,
        name: &str,
        check: impl AsyncFn(&mut Probe<'_>) -> Result<(), Violation> + 'static,
    ) -> Story<R, L, X> {
        self.then_do(|steps| steps.holds(name, check))
    }
}
