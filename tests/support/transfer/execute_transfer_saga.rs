use super::SettleTransfer;
use crate::support::CurrentActor;
use crate::support::account::{DepositMoney, WithdrawMoney};
use alchemy_domain_test::*;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub struct TransferInput {
    pub from: String,
    pub to: String,
    pub amount: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TransferRefused {
    SourceShort,
    DestinationRefused,
    NotApproved,
}

/// A manager's word on a large transfer.
pub struct Approval;
impl Signal for Approval {
    const NAME: &'static str = "Approval";
    type Value = bool;
}

/// Move money: debit, credit, and refund when the credit fails. Large transfers wait a day for approval.
pub struct ExecuteTransfer;

impl Saga for ExecuteTransfer {
    const NAME: &'static str = "ExecuteTransfer";
    type Input = TransferInput;
    type Output = ();
    type Rejection = TransferRefused;

    async fn run(
        &self,
        cx: Effects,
        key: String,
        input: TransferInput,
    ) -> Result<(), TransferRefused> {
        let cx = cx.with(CurrentActor::System);
        let settle = |failure: Option<&str>| SettleTransfer {
            transfer_id: key.clone(),
            failure: failure.map(str::to_string),
        };
        if input.amount >= 5000
            && cx.wait_for::<Approval>(Duration::from_hours(24)).await != Some(true)
        {
            let _ = cx.send(settle(Some("not approved"))).await;
            return Err(TransferRefused::NotApproved);
        }
        if cx
            .send(WithdrawMoney {
                account_id: input.from.clone(),
                amount: input.amount,
            })
            .await
            .is_err()
        {
            let _ = cx.send(settle(Some("source short"))).await;
            return Err(TransferRefused::SourceShort);
        }
        if cx
            .send(DepositMoney {
                account_id: input.to.clone(),
                amount: input.amount,
            })
            .await
            .is_err()
        {
            // The compensation: put the money back.
            let _ = cx
                .send(DepositMoney {
                    account_id: input.from.clone(),
                    amount: input.amount,
                })
                .await;
            let _ = cx.send(settle(Some("destination refused"))).await;
            return Err(TransferRefused::DestinationRefused);
        }
        let _ = cx.send(settle(None)).await;
        Ok(())
    }
}
