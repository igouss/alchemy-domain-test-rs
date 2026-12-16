use super::{CompleteTransfer, FailTransfer};
use crate::Cents;
use crate::CurrentActor;
use crate::account::{CreditTransfer, DebitRejection, DebitTransfer, RefundTransfer};
use alchemy_domain_test::saga::{Executes, Saga, Signal};
use alchemy_domain_test::{Effects, Message};

/// What an `ExecuteTransfer` run starts with: the transfer as `TransferRequested` recorded it.
#[derive(Clone, Debug, PartialEq, Message)]
pub struct TransferInput {
    /// The source account, by id.
    pub from: String,
    /// The destination account, by id.
    pub to: String,
    /// How much to move, in cents.
    pub amount: Cents,
    /// Who requested the transfer: a customer may only debit an account they own.
    pub requested_by: CurrentActor,
    /// Whether the run waits for `Approval` before it moves the money.
    pub needs_approval: bool,
}

/// Why a transfer's money did not move.
#[derive(Clone, Debug, PartialEq, Message)]
pub enum TransferRefused {
    /// The source account refused the debit.
    Debit(DebitRejection),
    /// The destination account is not open, so the money cannot arrive.
    DestinationClosed,
}

impl TransferRefused {
    /// Why the transfer failed, in the words the Transfer records.
    #[must_use]
    pub fn reason(&self) -> String {
        match self {
            TransferRefused::Debit(DebitRejection::NotOpen) => "source account not open".into(),
            TransferRefused::Debit(DebitRejection::NotOwner) => "not your account".into(),
            TransferRefused::Debit(DebitRejection::Frozen { reason }) => {
                format!("source frozen: {reason}")
            }
            TransferRefused::Debit(DebitRejection::InsufficientFunds { .. }) => {
                "insufficient funds".into()
            }
            TransferRefused::DestinationClosed => "destination account not open".into(),
        }
    }
}

/// How a large transfer's wait for approval ended: approved, or its window
/// closed first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Message)]
pub enum ApprovalOutcome {
    /// An agent approved the transfer: the money moves.
    Approved,
    /// The approval window closed first: the run ends, moving nothing.
    Expired,
}

/// What a large transfer's run waits for: `TransferExecution` passes on
/// what the Transfer decided.
#[derive(Debug, Signal)]
#[signal(value = ApprovalOutcome)]
pub struct Approval;

/// Move money for whoever requested it: wait for the Transfer to decide a
/// large one, debit the source, credit the destination, and refund the
/// debit when the credit fails. The outcome is recorded on the Transfer.
#[derive(Debug, Saga)]
#[saga(input = TransferInput, rejection = TransferRefused)]
pub struct ExecuteTransfer;

impl Executes<ExecuteTransfer> for ExecuteTransfer {
    async fn run(
        &self,
        cx: Effects,
        key: String,
        input: TransferInput,
    ) -> Result<(), TransferRefused> {
        if input.needs_approval && cx.wait(Approval).await == ApprovalOutcome::Expired {
            return Ok(());
        }
        let transfer_id = String::from(key.as_str());
        let moved = move_money(&cx, &transfer_id, input).await;
        let Ok(_) = match &moved {
            Ok(()) => cx.send(CompleteTransfer { transfer_id }).await,
            Err(refused) => cx.send(FailTransfer { transfer_id, reason: refused.reason() }).await,
        };
        moved
    }
}

/// Debit first: when the credit fails, the debit is refunded, so money is never made.
async fn move_money(
    cx: &Effects,
    transfer_id: &str,
    input: TransferInput,
) -> Result<(), TransferRefused> {
    let TransferInput { from, to, amount, requested_by, .. } = input;
    let transfer_id = transfer_id.to_owned();
    cx.send(DebitTransfer {
        account_id: from.clone(),
        transfer_id: transfer_id.clone(),
        amount,
        requested_by,
    })
    .await
    .map_err(TransferRefused::Debit)?;
    let refund = RefundTransfer { account_id: from, transfer_id: transfer_id.clone(), amount };
    cx.compensate(move |cx| async move {
        let Ok(_) = cx.send(refund).await;
    })
    .await;
    cx.send(CreditTransfer { account_id: to, transfer_id, amount })
        .await
        .map_err(|_| TransferRefused::DestinationClosed)?;
    Ok(())
}
