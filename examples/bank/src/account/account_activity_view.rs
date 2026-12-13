use super::{Account, AccountEvent};
use crate::{CurrentActor, Forbidden};
use alchemy_domain_test::read::{ReadRequest, Validates};
use alchemy_domain_test::{Fold, Folds, View};

/// An account's operational events, for support tooling, passed on
/// unchanged. Agents only.
#[derive(Debug, View)]
#[view(
    event = AccountEvent,
    sources(Account),
    context = CurrentActor,
    rejection = Forbidden,
)]
pub struct AccountActivity;

impl Folds<Account> for AccountActivity {
    fn emit(fold: &Fold<'_, Account>, (): &(), (): &()) -> Vec<AccountEvent> {
        match fold.event {
            AccountEvent::AccountFrozen { .. }
            | AccountEvent::AccountClosed
            | AccountEvent::OwnerChanged { .. }
            | AccountEvent::RefundStranded { .. }
            | AccountEvent::SettlementOnClosedAccount { .. } => vec![fold.event.clone()],
            _ => vec![],
        }
    }
}

impl Validates<AccountActivity> for AccountActivity {
    fn validate(
        &self,
        read: &ReadRequest<'_, CurrentActor>,
        _: Option<&()>,
    ) -> Result<(), Forbidden> {
        match read.context() {
            CurrentActor::Agent(_) => Ok(()),
            _ => Err(Forbidden {
                reason: format!("{} of account activity is for agents", read.mode()).into(),
            }),
        }
    }
}
