//! The bank example's account (`examples/bank`), on `Int`/`Str`: the
//! same decide/evolve run concretely (as a story would) and are proved.

use alchemy_domain_prove::Prove;
use alchemy_domain_test::model::Services;
use alchemy_domain_test::prelude::*;
use alchemy_domain_test::verify::prover::{Proof, Verdict};
use bank_domain::{
    Account, AccountEvent, AccountState, CurrentActor, WithdrawMoney, WithdrawRejection,
};

fn prove_account() -> Proof {
    Prove::<Account>::new().context::<CurrentActor>().run()
}

#[test]
fn the_account_is_proved_as_far_as_it_holds() {
    let report = prove_account();
    eprintln!("{report}");

    // A withdrawal never overdraws: proved for every state and input.
    assert!(
        report
            .verdict("NeverOverdrawn", "WithdrawMoney")
            .unwrap()
            .is_proved()
    );
    assert!(
        report
            .verdict("NeverOverdrawn", "OpenAccount")
            .unwrap()
            .is_proved()
    );
    assert!(
        report
            .verdict("NeverOverdrawn", "FlagAccount")
            .unwrap()
            .is_proved()
    );

    // A deposit accepts a negative amount: violated, and confirmed concretely.
    let Verdict::Violated(counterexample) =
        report.verdict("NeverOverdrawn", "DepositMoney").unwrap()
    else {
        panic!(
            "expected a violation, got {:?}",
            report.verdict("NeverOverdrawn", "DepositMoney").unwrap()
        );
    };
    assert!(
        counterexample.events.contains("MoneyDeposited"),
        "{counterexample:?}"
    );
    assert!(
        counterexample.after.contains("balance: -"),
        "{counterexample:?}"
    );

    // A withdrawal of an amount near i64::MIN overflows `balance - amount`.
    let death = report
        .command("WithdrawMoney")
        .unwrap()
        .dies
        .as_ref()
        .expect("withdraw dies");
    assert_eq!(death.defect, "attempt to subtract with overflow");
    assert!(
        death.counterexample.command.contains("amount: -"),
        "{death:?}"
    );
    // A deposit near i64::MAX overflows `balance + amount`.
    let death = report
        .command("DepositMoney")
        .unwrap()
        .dies
        .as_ref()
        .expect("deposit dies");
    assert_eq!(death.defect, "attempt to add with overflow");

    // Every command records an event from some state.
    for command in [
        "OpenAccount",
        "DepositMoney",
        "WithdrawMoney",
        "FlagAccount",
    ] {
        assert_eq!(
            report.command(command).unwrap().accepted,
            Some(true),
            "{command}"
        );
    }

    // A flagged account stays flagged, whatever the command.
    for command in [
        "OpenAccount",
        "DepositMoney",
        "WithdrawMoney",
        "FlagAccount",
    ] {
        assert!(
            report
                .verdict("AFlaggedAccountStaysFlagged", command)
                .unwrap()
                .is_proved(),
            "{command}"
        );
    }
    assert_eq!(report.rule("NeverOverdrawn").unwrap().initial, Some(true));
    assert!(!report.proved());
}

fn envelope() -> Envelope<'static> {
    Envelope::new(
        "a-1",
        "Account/a-1",
        1,
        Timestamp::from_millis(0),
        "c-1",
        "c-1",
    )
}

/// The same code, run concretely: the story of the library's README.
#[test]
fn the_same_code_runs_concretely() {
    let ann = Services::default().with(CurrentActor::Customer("ann".into()));
    let bob = Services::default().with(CurrentActor::Customer("bob".into()));
    let state = AccountState {
        owner: Some("ann".into()),
        balance: 100.into(),
        flagged: false,
    };
    let withdrawn = Account::decide(
        &state,
        &WithdrawMoney {
            account_id: "a-1".into(),
            amount: 30.into(),
        },
        &Cx::new(Timestamp::from_millis(0), "cmd-1", &ann),
    );
    assert_eq!(
        withdrawn,
        Ok(vec![AccountEvent::MoneyWithdrawn {
            amount: 30.into(),
            balance_after: 70.into()
        }])
    );
    let refused = Account::decide(
        &state,
        &WithdrawMoney {
            account_id: "a-1".into(),
            amount: 30.into(),
        },
        &Cx::new(Timestamp::from_millis(0), "cmd-1", &bob),
    );
    assert_eq!(refused, Err(WithdrawRejection::NotOwner));
    let after = Account::evolve(state, &withdrawn.unwrap()[0], &envelope());
    assert_eq!(after.balance, 70);
    assert_eq!(
        format!("{after:?}"),
        r#"AccountState { owner: Some("ann"), balance: 70, flagged: false }"#
    );
}

#[test]
#[should_panic(expected = "attempt to subtract with overflow")]
fn concrete_overflow_panics_as_it_does_in_a_proof() {
    let state = AccountState {
        owner: None,
        balance: 1.into(),
        flagged: false,
    };
    let _ = Account::decide(
        &state,
        &WithdrawMoney {
            account_id: "a".into(),
            amount: i64::MIN.into(),
        },
        &Cx::new(Timestamp::from_millis(0), "cmd-1", &Services::default()),
    );
}
