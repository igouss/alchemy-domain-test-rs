use crate::story::sealed::CheckOutcomeSealed;

/// What a story check closure (`state_is`, `view_is`, `emitted_is`, `resource`,
/// `query_is`, `query_page_is`) returns: `bool` (`true` when it holds) or
/// `Result<(), Violation>` (`Err` says why not).
///
/// # Examples
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::DefinitionError;
/// # use alchemy_domain_test::query::PageOptions;
/// # use bank_domain::*;
/// use alchemy_domain_test::story::{CheckOutcome, Violation};
///
/// fn has_balance(expected: i64) -> impl Fn(&Summary) -> bool {
///     move |summary| summary.balance == expected
/// }
///
/// fn positive<O: CheckOutcome>(make: impl Fn(bool) -> O) -> impl Fn(&Total) -> O {
///     move |total| make(total.total >= 0)
/// }
///
/// #[story]
/// fn main() -> Result<(), DefinitionError> {
///     let a1 = Account::at("a-1");
///     Story::new()
///         .given(
///             &a1,
///             [AccountEvent::AccountOpened { customer_id: "sam", owner: "sam", tax_id: "tax-sam" }],
///         )
///         .provide(CurrentActor::Customer("sam"))
///         .when(DepositMoney { account_id: "a-1", amount: 50 })
///         .then(&a1, [AccountEvent::MoneyDeposited { amount: 50, balance_after: 50 }])
///         .view_is(AccountSummary, "a-1", has_balance(50))
///         .query_is(
///             AccountTotal,
///             ForAccount { account: "a-1" },
///             positive(|ok| ok),
///         )
///         .query_page_is(
///             AccountMovements,
///             ForAccount { account: "a-1" },
///             PageOptions::new(),
///             |page| {
///                 (!page.entries.is_empty())
///                     .then_some(())
///                     .ok_or_else(|| Violation::new("expected at least one movement"))
///             },
///         )
///         .check_on(&InMemory::new(bank()?));
///     Ok(())
/// }
/// ```
///
/// A closure returning anything else is refused at compile time:
///
/// ```compile_fail,E0277
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::*;
/// #[story]
/// fn main() {
///     let _ = Story::new()
///         .provide(CurrentActor::Customer("sam"))
///         .query_is(AccountTotal, ForAccount { account: "a-1" }, |_| 42);
/// }
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a story check outcome",
    label = "a story check returns `bool` or `Result<(), Violation>`",
    note = "return `bool` (`true` when it holds), or `Result<(), Violation>` (`Err` says why not)"
)]
pub trait CheckOutcome: CheckOutcomeSealed {}

impl CheckOutcome for bool {}
impl CheckOutcome for Result<(), crate::story::Violation> {}

pub(crate) use checking::CheckFn;

mod checking {
    use super::CheckOutcome;

    pub trait CheckFn<T: ?Sized>: Fn(&T) -> Self::Outcome + 'static {
        type Outcome: CheckOutcome;
    }

    impl<T: ?Sized, O: CheckOutcome, F: Fn(&T) -> O + 'static> CheckFn<T> for F {
        type Outcome = O;
    }
}
