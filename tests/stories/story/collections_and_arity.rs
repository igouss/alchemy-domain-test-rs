use alchemy_domain_test::vault::Sealed;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Envelope, Handles, InMemory, Message, Model, Story, story,
};
use std::collections::{BTreeSet, VecDeque};
use std::convert::Infallible;

#[derive(Clone, Debug, PartialEq, Message)]
enum VaultedEvent {
    Stored {
        tags: BTreeSet<Sealed<String>>,
        queue: VecDeque<Sealed<String>>,
        labels: BTreeSet<String>,
        numbers: VecDeque<i64>,
    },
    LeakedSet {
        tags: BTreeSet<Sealed<String>>,
    },
    LeakedQueue {
        queue: VecDeque<Sealed<String>>,
    },
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct StoreVaulted {
    id: String,
    tags: BTreeSet<Sealed<String>>,
    queue: VecDeque<Sealed<String>>,
    labels: BTreeSet<String>,
    numbers: VecDeque<i64>,
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct LeakSet {
    id: String,
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct LeakQueue {
    id: String,
}

#[derive(Debug, Block)]
struct VaultBag;

impl Aggregate for VaultBag {
    type State = u32;
    type Event = VaultedEvent;
    type Commands = (StoreVaulted, LeakSet, LeakQueue);
    fn evolve(state: u32, _: &VaultedEvent, _: &Envelope<'_>) -> u32 {
        state + 1
    }
}

impl Handles<StoreVaulted> for VaultBag {
    fn target(cmd: &StoreVaulted) -> String {
        cmd.id.clone()
    }
    fn decide(_: &u32, cmd: &StoreVaulted, _: &Cx<'_>) -> Result<Vec<VaultedEvent>, Infallible> {
        Ok(vec![VaultedEvent::Stored {
            tags: cmd.tags.clone(),
            queue: cmd.queue.clone(),
            labels: cmd.labels.clone(),
            numbers: cmd.numbers.clone(),
        }])
    }
}

impl Handles<LeakSet> for VaultBag {
    fn target(cmd: &LeakSet) -> String {
        cmd.id.clone()
    }
    fn decide(_: &u32, _: &LeakSet, _: &Cx<'_>) -> Result<Vec<VaultedEvent>, Infallible> {
        Ok(vec![VaultedEvent::LeakedSet {
            tags: BTreeSet::from([Sealed::plain("s-1", "raw-secret".to_string())]),
        }])
    }
}

impl Handles<LeakQueue> for VaultBag {
    fn target(cmd: &LeakQueue) -> String {
        cmd.id.clone()
    }
    fn decide(_: &u32, _: &LeakQueue, _: &Cx<'_>) -> Result<Vec<VaultedEvent>, Infallible> {
        Ok(vec![VaultedEvent::LeakedQueue {
            queue: VecDeque::from([Sealed::plain("q-1", "raw-secret".to_string())]),
        }])
    }
}

fn vault_model() -> InMemory {
    InMemory::new(Model::builder("VaultBag").aggregate(VaultBag).build().unwrap())
}

#[test]
#[story]
fn btreeset_and_vecdeque_seal_and_fingerprint_and_reject_unsealed_events() {
    let model = vault_model();
    let bag = VaultBag::at("b-1");

    Story::new()
        .when_as(
            "store-1",
            StoreVaulted {
                id: "b-1",
                tags: [Sealed::plain("s-b", "two"), Sealed::plain("s-a", "one")],
                queue: [Sealed::plain("q-1", "first"), Sealed::plain("q-2", "second")],
                labels: ["beta", "alpha"],
                numbers: [1, 2, 3],
            },
        )
        .then(
            &bag,
            [VaultedEvent::Stored {
                tags: [Sealed::in_test("s-a", "one"), Sealed::in_test("s-b", "two")],
                queue: [Sealed::in_test("q-1", "first"), Sealed::in_test("q-2", "second")],
                labels: ["alpha", "beta"],
                numbers: [1, 2, 3],
            }],
        )
        .when_as(
            "store-1",
            StoreVaulted {
                id: "b-1",
                tags: [Sealed::plain("s-b", "two"), Sealed::plain("s-a", "one")],
                queue: [Sealed::plain("q-1", "first"), Sealed::plain("q-2", "second")],
                labels: ["beta", "alpha"],
                numbers: [1, 2, 3],
            },
        )
        .then_nothing(&bag)
        .when_as(
            "store-1",
            StoreVaulted {
                id: "b-1",
                tags: [Sealed::plain("s-b", "other-two"), Sealed::plain("s-a", "other-one")],
                queue: [Sealed::plain("q-1", "other-first"), Sealed::plain("q-2", "other-second")],
                labels: ["beta", "alpha"],
                numbers: [1, 2, 3],
            },
        )
        .reused("store-1")
        .then_nothing(&bag)
        .check_on(&model);

    let set_leak = Story::new().when(LeakSet { id: "b-1" }).outcome_on(&model).expect_err("leaks");
    assert_eq!(
        set_leak.reason(),
        "When: Unsealed: LeakedSet holds a value for s-1 that was never sealed: seal it with the Vault, or send it in a command"
    );

    let queue_leak =
        Story::new().when(LeakQueue { id: "b-1" }).outcome_on(&model).expect_err("leaks");
    assert_eq!(
        queue_leak.reason(),
        "When: Unsealed: LeakedQueue holds a value for q-1 that was never sealed: seal it with the Vault, or send it in a command"
    );

    let shredded = Story::new()
        .shred("s-b")
        .when(StoreVaulted {
            id: "b-1",
            tags: [Sealed::plain("s-a", "one"), Sealed::plain("s-b", "two")],
            queue: [],
            labels: [],
            numbers: [],
        })
        .outcome_on(&model)
        .expect_err("shredded subject inside collection");
    assert_eq!(
        shredded.reason(),
        "When: SubjectShredded: s-b was shredded, and nothing is sealed for a shredded subject: shred with { reuse: true } when the subject may come back"
    );
}

#[test]
#[story]
fn collections_and_twelve_tuple_format_as_code() {
    let event =
        VaultedEvent::Stored { tags: [], queue: [], labels: ["beta", "alpha"], numbers: [1, 2, 3] };
    let rendered = std::fmt::from_fn(|f| event.fmt_code(f)).to_string();
    assert_eq!(
        rendered,
        "VaultedEvent::Stored { tags: [], queue: [], labels: [\"alpha\", \"beta\"], numbers: [1, 2, 3] }"
    );

    let twelve: (u8, u8, u8, u8, u8, u8, u8, u8, u8, u8, u8, u8) =
        (1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12);
    assert_eq!(
        std::fmt::from_fn(|f| twelve.fmt_code(f)).to_string(),
        "(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12)"
    );
    assert_eq!(twelve.tag(), "tuple");
}

macro_rules! unit_cmd {
    ($name:ident, $num:expr) => {
        #[derive(Clone, Debug, PartialEq, Message, Command)]
        struct $name {
            id: String,
        }

        impl Handles<$name> for Twelve {
            fn target(cmd: &$name) -> String {
                cmd.id.clone()
            }
            fn decide(_: &u32, _: &$name, _: &Cx<'_>) -> Result<Vec<Ticked>, Infallible> {
                Ok(vec![Ticked { step: $num }])
            }
        }
    };
}

#[derive(Clone, Debug, PartialEq, Message)]
struct Ticked {
    step: u8,
}

#[derive(Debug, Block)]
struct Twelve;

impl Aggregate for Twelve {
    type State = u32;
    type Event = Ticked;
    type Commands = (C1, C2, C3, C4, C5, C6, C7, C8, C9, C10, C11, C12);
    fn evolve(state: u32, _: &Ticked, _: &Envelope<'_>) -> u32 {
        state + 1
    }
}

unit_cmd!(C1, 1);
unit_cmd!(C2, 2);
unit_cmd!(C3, 3);
unit_cmd!(C4, 4);
unit_cmd!(C5, 5);
unit_cmd!(C6, 6);
unit_cmd!(C7, 7);
unit_cmd!(C8, 8);
unit_cmd!(C9, 9);
unit_cmd!(C10, 10);
unit_cmd!(C11, 11);
unit_cmd!(C12, 12);

#[test]
#[story]
fn aggregate_accepts_flat_twelve_command_tuple() {
    let model = InMemory::new(Model::builder("Twelve").aggregate(Twelve).build().unwrap());
    let inst = Twelve::at("t-1");
    Story::new()
        .when(C1 { id: "t-1" })
        .then(&inst, [Ticked { step: 1 }])
        .when(C12 { id: "t-1" })
        .then(&inst, [Ticked { step: 12 }])
        .state(&inst, 2)
        .check_on(&model);
}
