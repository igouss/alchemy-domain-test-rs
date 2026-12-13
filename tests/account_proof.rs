//! The bank example's account (`examples/bank`), on `Int`/`Str`: the
//! same decide/evolve run concretely (as a story would) and are proved.

use alchemy_domain_test::model::Services;
use alchemy_domain_test::prove::Proof;
use alchemy_domain_test::prove::ProofKind;
use alchemy_domain_test::prove::Prove;
use alchemy_domain_test::{Aggregate, Cx, Envelope, Handles, Timestamp, story};
use bank_domain::{
    Account, AccountEvent, AccountState, CurrentActor, DepositMoney, Open, Today, WithdrawMoney,
    WithdrawRejection,
};

fn prove_account() -> Proof {
    Prove::new(Account).run()
}

#[test]
fn the_account_is_proved_as_far_as_it_holds() {
    let report = prove_account();

    // Money leaves only past the balance check, and an amount is never
    // negative, so money coming in cannot overdraw either.
    for command in [
        "WithdrawMoney",
        "DebitTransfer",
        "OpenAccount",
        "ChangeOwner",
        "FreezeAccount",
        "CloseAccount",
        "DepositMoney",
        "CreditTransfer",
        "RefundTransfer",
        "RecordSettlement",
    ] {
        let verdict = report.verdict("NeverOverdrawn", command).unwrap();
        assert!(verdict.is_proved(), "{command}: {verdict:?}");
    }

    // Money out cannot overflow: an amount is at most the balance, and a
    // day's withdrawals stay within the limit.
    for command in ["WithdrawMoney", "DebitTransfer"] {
        let dies = &report.command(command).unwrap().dies;
        assert!(dies.is_none(), "{command}: {dies:?}");
    }
    // Money in overflows `balance + amount` from a balance near i64::MAX.
    for command in ["DepositMoney", "CreditTransfer", "RefundTransfer", "RecordSettlement"] {
        let death = report.command(command).unwrap().dies.as_ref();
        let death = death.unwrap_or_else(|| panic!("{command} does not die"));
        assert_eq!(death.defect, "Int addition overflowed", "{command}");
    }

    // Every command records an event from some state; the day's limit
    // holds whatever it does, and a closed or frozen account stays so.
    for command in [
        "OpenAccount",
        "ChangeOwner",
        "DepositMoney",
        "WithdrawMoney",
        "FreezeAccount",
        "CloseAccount",
        "DebitTransfer",
        "CreditTransfer",
        "RefundTransfer",
        "RecordSettlement",
    ] {
        assert_eq!(report.command(command).unwrap().accepted, Some(true), "{command}");
        assert!(report.verdict("WithinDailyLimit", command).unwrap().is_proved(), "{command}");
        for rule in ["AClosedAccountStaysClosed", "AFrozenAccountStaysFrozen"] {
            assert!(report.verdict(rule, command).unwrap().is_proved(), "{rule}: {command}");
        }
    }
    assert_eq!(
        report.rule("NeverOverdrawn").unwrap().kind,
        ProofKind::Invariant { initially: true }
    );
    assert!(!report.proved());
}

/// Ann's open account, holding `balance`, with `withdrawn` taken out on the epoch's day.
#[story]
fn anns(balance: i64, withdrawn: i64) -> AccountState {
    AccountState::Open(Open {
        customer_id: "ann",
        owner: "ann",
        balance: balance.into(),
        frozen: None,
        today: Today { day: Timestamp::from_millis(0), withdrawn: withdrawn.into() },
    })
}

fn envelope() -> Envelope<'static> {
    Envelope::new("a-1", "Account/a-1", 1, Timestamp::from_millis(0), "c-1", "c-1")
}

/// The same code, run concretely: the story of docs/stories.md.
#[test]
#[story]
fn the_same_code_runs_concretely() {
    let ann = Services::default().with(CurrentActor::Customer("ann"));
    let bob = Services::default().with(CurrentActor::Customer("bob"));
    let sent =
        |services| Cx::new(Timestamp::from_millis(0), "cmd-1", services).declaring().unwrap();
    let state = anns(100, 0);
    let withdrawn =
        Account::decide(&state, &WithdrawMoney { account_id: "a-1", amount: 30 }, &sent(&ann));
    assert_eq!(withdrawn, Ok(vec![AccountEvent::MoneyWithdrawn { amount: 30, balance_after: 70 }]));
    let refused =
        Account::decide(&state, &WithdrawMoney { account_id: "a-1", amount: 30 }, &sent(&bob));
    assert_eq!(refused, Err(WithdrawRejection::NotOwner));
    assert_eq!(Account::evolve(state, &withdrawn.unwrap()[0], &envelope()), anns(70, 30));
}

#[test]
#[should_panic(expected = "Int addition overflowed")]
#[story]
fn concrete_overflow_panics_as_it_does_in_a_proof() {
    // The proof's deposit that dies: `balance + amount` overflows.
    let state = anns(i64::MAX, 0);
    let ann = Services::default().with(CurrentActor::Customer("ann"));
    let _ = Account::decide(
        &state,
        &DepositMoney { account_id: "a", amount: 1 },
        &Cx::new(Timestamp::from_millis(0), "cmd-1", &ann).declaring().unwrap(),
    );
}
