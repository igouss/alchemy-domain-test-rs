//! A spec's `holds` step: a named check of what the system holds, which
//! reads it through its queries, as a driver verification's invariant does.

use crate::dynamic::Name;

use super::Spec;
use super::dyn_spec::DynSpec;
use super::probe::{Probe, Violation, probe_check};
use super::step::SpecStep;

impl<Last> Spec<Last> {
    /// The system holds `check` now: an `async` closure (or `async fn`)
    /// that asks queries through a [`Probe`] and says why not with a [`Violation`].
    /// A query it asks that dies fails the step, whatever the check says.
    /// The same check is a driver verification's
    /// [`invariant`](crate::verify::Verify::invariant), whose
    /// counterexample ends with this step:
    ///
    /// ```
    /// # use alchemy_domain_test::prelude::*;
    /// # use alchemy_domain_test::spec::{Probe, Violation};
    /// # use alchemy_domain_test::host::Host;
    /// # use bank_domain::*;
    /// async fn a_total_is_never_negative(probe: &mut Probe<'_>) -> Result<(), Violation> {
    ///     let total = probe.query::<AccountTotal>(ForAccount { account: "a-1".into() }).await?;
    ///     if total.total < 0 {
    ///         return Err(format!("the total is {:?}", total.total).into());
    ///     }
    ///     Ok(())
    /// }
    ///
    /// Spec::new()
    ///     .setup(DepositMoney { account_id: "a-1".into(), amount: 100.into() })
    ///     .holds("ATotalIsNeverNegative", a_total_is_never_negative)
    ///     .check_on(&HostDriver::new(bank()));
    /// ```
    pub fn holds(
        self,
        name: &str,
        check: impl AsyncFn(&mut Probe<'_>) -> Result<(), Violation> + 'static,
    ) -> Spec {
        self.then_do(|steps| steps.holds(name, check))
    }
}

impl DynSpec {
    /// The system holds `check` now: see [`Spec::holds`].
    pub fn holds(
        self,
        name: &str,
        check: impl AsyncFn(&mut Probe<'_>) -> Result<(), Violation> + 'static,
    ) -> Self {
        self.step(SpecStep::Holds {
            name: Name::new(name),
            check: probe_check(check),
        })
    }
}
