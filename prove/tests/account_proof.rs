//! The bank example's account (`examples/bank`), on `Int`/`Str`: the
//! same decide/evolve run concretely (as a story would) and are proved.

use alchemy_domain_prove::Prove;
use alchemy_domain_test::model::Services;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::prover::{Proof, Verdict};
use bank_domain::{
    Account, AccountEvent, AccountState, CurrentActor, Open, Today, WithdrawMoney,
    WithdrawRejection,
};

fn prove_account() -> Proof {
    Prove::new(Account).context::<CurrentActor>().run()
}

#[test]
fn the_account_is_proved_as_far_as_it_holds() {
    let report = prove_account();

    // Money leaves only past the balance check: proved for every state and input.
    for command in
        ["WithdrawMoney", "DebitTransfer", "OpenAccount", "FreezeAccount", "CloseAccount"]
    {
        assert!(report.verdict("NeverOverdrawn", command).unwrap().is_proved(), "{command}");
    }

    // A deposit accepts a negative amount: violated, and confirmed concretely.
    let Verdict::Violated(counterexample) =
        report.verdict("NeverOverdrawn", "DepositMoney").unwrap()
    else {
        panic!(
            "expected a violation, got {:?}",
            report.verdict("NeverOverdrawn", "DepositMoney").unwrap()
        );
    };
    assert!(counterexample.events.contains("MoneyDeposited"), "{counterexample:?}");
    assert!(counterexample.after.contains("balance: -"), "{counterexample:?}");
    // So does every credit the account cannot refuse.
    for command in ["CreditTransfer", "RefundTransfer", "RecordSettlement"] {
        let verdict = report.verdict("NeverOverdrawn", command).unwrap();
        assert!(matches!(verdict, Verdict::Violated(_)), "{command}: {verdict:?}");
    }

    // A withdrawal of an amount near i64::MIN overflows the day's
    // `withdrawn + amount`, and a debit's `balance - amount`.
    let death = report.command("WithdrawMoney").unwrap().dies.as_ref().expect("withdraw dies");
    assert_eq!(death.defect, "Int addition overflowed");
    assert!(death.counterexample.command.contains("amount: -"), "{death:?}");
    let death = report.command("DebitTransfer").unwrap().dies.as_ref().expect("debit dies");
    assert_eq!(death.defect, "Int subtraction overflowed");
    assert!(death.counterexample.command.contains("amount: -"), "{death:?}");
    // A deposit near i64::MAX overflows `balance + amount`.
    let death = report.command("DepositMoney").unwrap().dies.as_ref().expect("deposit dies");
    assert_eq!(death.defect, "Int addition overflowed");

    // Every command records an event from some state; the day's limit
    // holds whatever it does, and a closed or frozen account stays so.
    for command in [
        "OpenAccount",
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
    assert_eq!(report.rule("NeverOverdrawn").unwrap().initial, Some(true));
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
    let state = anns(100, 0);
    let withdrawn = Account::decide(
        &state,
        &WithdrawMoney { account_id: "a-1", amount: 30 },
        &Cx::new(Timestamp::from_millis(0), "cmd-1", &ann),
    );
    assert_eq!(withdrawn, Ok(vec![AccountEvent::MoneyWithdrawn { amount: 30, balance_after: 70 }]));
    let refused = Account::decide(
        &state,
        &WithdrawMoney { account_id: "a-1", amount: 30 },
        &Cx::new(Timestamp::from_millis(0), "cmd-1", &bob),
    );
    assert_eq!(refused, Err(WithdrawRejection::NotOwner));
    assert_eq!(Account::evolve(state, &withdrawn.unwrap()[0], &envelope()), anns(70, 30));
}

#[test]
#[should_panic(expected = "Int addition overflowed")]
#[story]
fn concrete_overflow_panics_as_it_does_in_a_proof() {
    // The proof's withdrawal that dies: the day's `withdrawn + amount` overflows.
    let state = anns(1, -1);
    let _ = Account::decide(
        &state,
        &WithdrawMoney { account_id: "a", amount: Int::new(i64::MIN) },
        &Cx::new(Timestamp::from_millis(0), "cmd-1", &Services::default()),
    );
}
