//! An operation that declares several errors: the policy handles each one,
//! and a story fails or asserts a call with either.

use super::*;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum DoorEvent {
    CodeRequested { code: String },
    CodeOutcome { outcome: String },
}

#[derive(Debug)]
pub struct Door;

impl Aggregate for Door {
    const NAME: &'static str = "Door";
    type State = ();
    type Event = DoorEvent;
    type Commands = (RequestCode, RecordOutcome);
    fn evolve((): (), _: &DoorEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct RequestCode {
    pub id: String,
    pub code: String,
}

impl Command for RequestCode {
    const NAME: &'static str = "RequestCode";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}

impl Handles<RequestCode> for Door {
    fn target(command: &RequestCode) -> String {
        command.id.clone()
    }
    fn decide((): &(), command: &RequestCode, _: &Cx<'_>) -> Result<Vec<DoorEvent>, Never> {
        Ok(vec![DoorEvent::CodeRequested { code: command.code.clone() }])
    }
    fn reply((): &(), _: &RequestCode) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct RecordOutcome {
    pub id: String,
    pub outcome: String,
}

impl Command for RecordOutcome {
    const NAME: &'static str = "RecordOutcome";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}

impl Handles<RecordOutcome> for Door {
    fn target(command: &RecordOutcome) -> String {
        command.id.clone()
    }
    fn decide((): &(), command: &RecordOutcome, _: &Cx<'_>) -> Result<Vec<DoorEvent>, Never> {
        Ok(vec![DoorEvent::CodeOutcome { outcome: command.outcome.clone() }])
    }
    fn reply((): &(), _: &RecordOutcome) {}
}

/// The keypad's one operation (upstream's `Keypad.setCode`).
#[derive(Clone, Debug, PartialEq, Message)]
pub struct SetCode {
    pub code: String,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct CodeSet {
    pub code_id: String,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum KeypadError {
    LockOffline,
    CodeTaken { code: String },
}

impl Operation for SetCode {
    const SYSTEM: &'static str = "Keypad";
    const NAME: &'static str = "setCode";
    type Output = CodeSet;
    type Error = KeypadError;
}

/// Sets each requested code on the lock, and records how that went.
pub struct SetCodeOnLock;

impl Policy for SetCodeOnLock {
    const NAME: &'static str = "SetCodeOnLock";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Door>();
    }
}

impl Reacts<Door> for SetCodeOnLock {
    fn reacts_to(event: &DoorEvent) -> bool {
        matches!(event, DoorEvent::CodeRequested { .. })
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Door>) {
        let DoorEvent::CodeRequested { code } = trigger.event else {
            return;
        };
        let outcome = match cx.call(SetCode { code }).await {
            Ok(CodeSet { code_id }) => format!("set {code_id}"),
            Err(KeypadError::LockOffline) => "offline".to_string(),
            Err(KeypadError::CodeTaken { code }) => format!("taken {code}"),
        };
        let _ = cx.send(RecordOutcome { id: trigger.source.id().into(), outcome }).await;
    }
}

fn doors() -> InMemory {
    InMemory::new(
        Model::builder("Doors")
            .aggregate(Door)
            .policy(|_| SetCodeOnLock)
            .build()
            .expect("the doors are well defined"),
    )
}

/// Upstream: Story.test.ts "fails a pending call with each declared error"
#[test]
#[story]
fn fails_a_pending_call_with_each_declared_error() {
    let d1 = Door::at("d-1");
    Story::new()
        .when(RequestCode { id: "d-1", code: "1234" })
        .then(&d1, [DoorEvent::CodeRequested { code: "1234" }])
        .call(|set: &SetCode| set.code == "1234")
        .fail::<SetCode>(KeypadError::LockOffline)
        .then(&d1, [DoorEvent::CodeOutcome { outcome: "offline" }])
        .when(RequestCode { id: "d-1", code: "5678" })
        .then(&d1, [DoorEvent::CodeRequested { code: "5678" }])
        .call(|set: &SetCode| set.code == "5678")
        .fail::<SetCode>(KeypadError::CodeTaken { code: "5678" })
        .then(&d1, [DoorEvent::CodeOutcome { outcome: "taken 5678" }])
        .check_on(&doors().stub::<SetCode>());
}

/// Upstream: Story.test.ts "answers a call with its success when it declares several errors"
#[test]
#[story]
fn answers_a_call_with_its_success_when_it_declares_several_errors() {
    Story::new()
        .when(RequestCode { id: "d-1", code: "1234" })
        .call(|set: &SetCode| set.code == "1234")
        .succeed::<SetCode>(CodeSet { code_id: "k_1" })
        .then(
            &Door::at("d-1"),
            [
                DoorEvent::CodeRequested { code: "1234" },
                DoorEvent::CodeOutcome { outcome: "set k_1" },
            ],
        )
        .check_on(&doors().stub::<SetCode>());
}

/// Upstream: Story.test.ts "a real call fails with either declared error"
#[test]
#[story]
fn a_real_call_fails_with_either_declared_error() {
    let keypad = doors().adapter(|SetCode { code }| async move {
        Err(if code == "0000" { KeypadError::CodeTaken { code } } else { KeypadError::LockOffline })
    });
    Story::new()
        .when(RequestCode { id: "d-1", code: "0000" })
        .call(|set: &SetCode| set.code == "0000")
        .failed::<SetCode>(KeypadError::CodeTaken { code: "0000" })
        .then(
            &Door::at("d-1"),
            [
                DoorEvent::CodeRequested { code: "0000" },
                DoorEvent::CodeOutcome { outcome: "taken 0000" },
            ],
        )
        .check_on(&keypad);
}
