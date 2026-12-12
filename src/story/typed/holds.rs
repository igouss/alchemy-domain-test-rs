//! A story's `holds` step: a named check of what the system holds, which
//! reads it through its queries, as a driver verification's invariant does.

use crate::dynamic::Name;
use crate::story::{Probe, Step, Story, Violation, probe_check};

impl<R, L, X: 'static> Story<R, L, X> {
    /// The system holds `check` now: an `async` closure (or `async fn`)
    /// that asks queries through a [`Probe`] and says why not with a
    /// [`Violation`]. A query it asks that dies fails the step, whatever the
    /// check says. Its probe carries what the story carries, `X`: a query
    /// that declares a request context is asked with what the story carries
    /// of it. A driver verification's
    /// [`invariant`](crate::verify::Verify::invariant) ends its
    /// counterexample with this step: a check both run is generic over what
    /// its probe carries (see [`AsProvided`](crate::story::AsProvided)).
    ///
    /// ```
    /// # use alchemy_domain_test::prelude::*;
    /// # use alchemy_domain_test::story::{Probe, Violation};
    /// # use bank_domain::*;
    /// # use alchemy_domain_test::model::DefinitionError;
    /// #[story]
    /// async fn a_total_is_never_negative(
    ///     probe: &mut Probe<'_, CurrentActor>,
    /// ) -> Result<(), Violation> {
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
    ///
    /// A query the check asks of what declares a context the story does not
    /// carry does not compile, as the story's own step would not:
    ///
    /// ```compile_fail,E0277
    /// # use alchemy_domain_test::prelude::*;
    /// # use alchemy_domain_test::query::PageOptions;
    /// # use bank_domain::*;
    /// #[story]
    /// fn main() {
    ///     let _ = Story::new().holds("SeesItsMovements", async |probe| {
    ///         let page = PageOptions::new();
    ///         probe.query_page(AccountMovements, ForAccount { account: "a-1" }, page).await?;
    ///         Ok(())
    ///     });
    ///     // error[E0277]: `AccountMovements` needs `.provide(CurrentActor)` before it
    /// }
    /// ```
    pub fn holds(
        self,
        name: &str,
        check: impl AsyncFn(&mut Probe<'_, X>) -> Result<(), Violation> + 'static,
    ) -> Story<R, L, X> {
        let check = probe_check(self.carried.clone(), check);
        self.then_do(|steps| steps.step(Step::Holds { name: Name::new(name), check }))
    }
}
