//! A story's `holds` steps: a named check of what the system holds, which reads it through its
//! queries, as a driver verification's invariant does; or a rule of the model, held as `Verify`
//! holds it.

use crate::Story;
use crate::block::Name;
use crate::story::{
    AsProvided, ClientStep, ModelStep, Probe, Step, Violation, WhiteBox, as_provided, probe_check,
};
use crate::verify::RuleId;

impl<R, L, X: 'static> Story<R, L, X> {
    /// The system holds `check` now: an `async` closure (or `async fn`)
    /// that asks queries through a [`Probe`] and says why not with a
    /// [`Violation`]. A query it asks that dies fails the step, whatever the
    /// check says. Its probe carries what the story carries, `X`: a query
    /// that declares a request context is asked with what the story carries
    /// of it.
    ///
    /// ```
    /// # use alchemy_domain_test::prelude::*;
    /// # use alchemy_domain_test::story::{Probe, Violation};
    /// # use bank_domain::*;
    /// # use alchemy_domain_test::DefinitionError;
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
        name: impl Into<Name>,
        check: impl AsyncFn(&mut Probe<'_, X>) -> Result<(), Violation> + 'static,
    ) -> Story<R, L, X> {
        let check = probe_check(self.carried.clone(), check);
        let holds = Step::Client(ClientStep::Holds { name: name.into(), check });
        self.then_do(|steps| steps.step(holds))
    }

    /// The system holds `check` now, asked as a driver verification's
    /// [`invariant`](crate::Verify::invariant) asks it: its probe
    /// ([`AsProvided`]) asks each query with what the story provided last,
    /// and one of a context that lacks dies, as the system does. A
    /// verification's counterexample ends with this step, so an invariant's
    /// check, written once, is pasted into it as it is.
    pub fn holds_as_provided(
        self,
        name: impl Into<Name>,
        check: impl AsyncFn(&mut Probe<'_, AsProvided>) -> Result<(), Violation> + 'static,
    ) -> Story<R, L, X> {
        let holds =
            Step::Client(ClientStep::Holds { name: name.into(), check: as_provided(check) });
        self.then_do(|steps| steps.step(holds))
    }

    /// The model's rule `rule` of `owner` (as `Verify`'s report names it: the aggregate, the
    /// decision's command, or the model) has held all along, up to this step, in every run of the
    /// story, as [`Verify`](crate::Verify) holds it: an invariant or a transition at each commit,
    /// one of the model's invariants or relations after each step that leaves nothing to react.
    /// An `eventually` is held at this step, which needs nothing left to run. A `sometimes` is
    /// reached, not held: it fails the step, as a rule the model does not have does. The story
    /// `Verify` prints for a rule it breaks ends with this step. See [the crate's
    /// example](crate#examples).
    pub fn holds_rule(
        self,
        owner: impl Into<Name>,
        rule: impl Into<Name>,
    ) -> Story<WhiteBox, L, X> {
        let rule = RuleId::new(owner, rule);
        self.then_do(|steps| steps.step(Step::Model(ModelStep::HoldsRule { rule })))
    }

    /// Typed shorthand for [`holds_rule`](Self::holds_rule) when the owner is a [`Block`](crate::Block)
    /// (for example, `.holds_rule_of::<Account>("NeverOverdrawn")`).
    pub fn holds_rule_of<B: crate::Block>(self, rule: impl Into<Name>) -> Story<WhiteBox, L, X> {
        let rule = RuleId::of::<B>(rule);
        self.then_do(|steps| steps.step(Step::Model(ModelStep::HoldsRule { rule })))
    }
}
