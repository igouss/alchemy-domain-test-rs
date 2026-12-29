//! Bounded model checking proofs for `alchemy-domain-test` using Kani (`#[cfg(kani)]`).

use alchemy_domain_test::decision::{Decision, Slot};
use alchemy_domain_test::query::PageOptions;
use alchemy_domain_test::rewrite::{Compaction, Rewrite};
use alchemy_domain_test::vault::Sealed;
use alchemy_domain_test::verify::kani::{
    prove_all_commands, prove_compaction, prove_decision, prove_rewrite,
};
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Handles, Invariant, Message, Redacted, Timestamp, rule,
};
use std::convert::Infallible;
use std::time::Duration;

const DAY_MS: i64 = 86_400_000;

#[kani::proof]
fn prove_page_options_request_bounds() {
    let take: Option<u32> = kani::any();
    let default_take: u32 = kani::any();
    let max_take: u32 = kani::any();
    let opts = match take {
        Some(t) => PageOptions::new().take(t),
        None => PageOptions::new(),
    };
    let req = opts.request(default_take, max_take);
    assert!(req.take >= 1);
    assert!(req.take <= max_take.max(1));
}

#[kani::proof]
fn prove_timestamp_checked_arithmetic_and_millis_roundtrip() {
    let m: i64 = kani::any();
    let ts = Timestamp::from_millis(m);
    assert_eq!(ts.millis(), m);

    let secs: u64 = kani::any();
    let nanos: u32 = kani::any();
    kani::assume(nanos < 1_000_000_000);
    let dur = Duration::new(secs, nanos);

    if let Some(added) = ts.checked_add(dur) {
        assert!(added >= ts);
    }
    if let Some(subbed) = ts.checked_sub(dur) {
        assert!(subbed <= ts);
    }

    if (Timestamp::MIN.millis()..=Timestamp::MAX.millis()).contains(&m) {
        let sod = ts.start_of_day();
        assert!(sod <= ts);
        assert!(ts.millis() - sod.millis() < DAY_MS);
    }
}

#[derive(Debug, Block)]
struct BoundedVault;

#[derive(Clone, Debug, Default, PartialEq, Message)]
struct VaultState {
    amount: i16,
}

impl kani::Arbitrary for VaultState {
    fn any() -> Self {
        VaultState { amount: kani::any() }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
enum VaultEvent {
    Put(i16),
    Cleared,
}

impl Aggregate for BoundedVault {
    type State = VaultState;
    type Event = VaultEvent;
    type Commands = (Put, Clear);

    fn evolve(state: VaultState, event: &VaultEvent, _: &Envelope<'_>) -> VaultState {
        match event {
            VaultEvent::Put(delta) => VaultState { amount: state.amount.saturating_add(*delta) },
            VaultEvent::Cleared => VaultState { amount: 0 },
        }
    }

    fn invariants() -> Vec<Invariant<VaultState>> {
        vec![Invariant::new("NonNeg", rule!(|s| s.amount >= 0))]
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Put(i16);

impl kani::Arbitrary for Put {
    fn any() -> Self {
        Put(kani::any())
    }
}

impl Handles<Put> for BoundedVault {
    fn target(_: &Put) -> String {
        "v".into()
    }
    fn decide(state: &VaultState, cmd: &Put, _: &Cx<'_>) -> Result<Vec<VaultEvent>, Infallible> {
        let next = state.amount.saturating_add(cmd.0);
        if cmd.0 <= 0 || next < state.amount {
            return Ok(vec![]);
        }
        Ok(vec![VaultEvent::Put(cmd.0)])
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Clear;

impl kani::Arbitrary for Clear {
    fn any() -> Self {
        Clear
    }
}

impl Handles<Clear> for BoundedVault {
    fn target(_: &Clear) -> String {
        "v".into()
    }
    fn decide(_: &VaultState, _: &Clear, _: &Cx<'_>) -> Result<Vec<VaultEvent>, Infallible> {
        Ok(vec![VaultEvent::Cleared])
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct MoveAll;

#[derive(Debug, Block)]
struct MoveAllDec;

impl Decision for MoveAllDec {
    type Command = MoveAll;
    type Reads = (Slot<BoundedVault>, Slot<BoundedVault>);
    fn reads(_: &MoveAll) -> (String, String) {
        ("a".into(), "b".into())
    }
    fn decide((a, b): &mut Self::Reads, _: &MoveAll, _: &Cx<'_>) -> Result<(), Infallible> {
        let amt = a.state().amount;
        if amt > 0 {
            a.record(VaultEvent::Cleared);
            b.record(VaultEvent::Put(amt));
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Message, Block)]
struct DropPuts;

impl Rewrite for DropPuts {
    type Aggregate = BoundedVault;
    fn event(&self, event: &VaultEvent, _: &Envelope<'_>) -> Option<VaultEvent> {
        match event {
            VaultEvent::Put(_) => None,
            VaultEvent::Cleared => Some(VaultEvent::Cleared),
        }
    }
}

#[derive(Debug, Block)]
struct SnapVault;

impl Compaction for SnapVault {
    type Aggregate = BoundedVault;
    fn rollup(state: &VaultState, _: &str, _: u64) -> Vec<VaultEvent> {
        vec![VaultEvent::Put(state.amount)]
    }
}

#[kani::proof]
fn prove_kani_support_value_types() {
    let ts: Timestamp = kani::any();
    assert!((Timestamp::MIN..=Timestamp::MAX).contains(&ts));
    let red: Redacted<u8> = kani::any();
    let _ = red.value();
    let sealed: Sealed<u8> = kani::any();
    assert!(!sealed.is_plain());
}

#[kani::proof]
#[kani::unwind(4)]
fn prove_kani_support_all_commands() {
    prove_all_commands::<BoundedVault>();
}

#[kani::proof]
#[kani::unwind(4)]
fn prove_kani_support_decision() {
    let a: VaultState = kani::any();
    let b: VaultState = kani::any();
    let now: Timestamp = kani::any();
    prove_decision::<MoveAllDec>(&(a, b), &MoveAll, &(), now);
}

#[kani::proof]
#[kani::unwind(4)]
fn prove_kani_support_rewrite_and_compaction() {
    let e0 = if kani::any() { VaultEvent::Put(kani::any()) } else { VaultEvent::Cleared };
    let e1 = if kani::any() { VaultEvent::Put(kani::any()) } else { VaultEvent::Cleared };
    let now: Timestamp = kani::any();
    prove_rewrite(&DropPuts, "v", &[e0, e1], now);
    let state: VaultState = kani::any();
    prove_compaction::<SnapVault>(&state, "v", 1, now);
}
