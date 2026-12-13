//! Each run of a model (each order a story explores, each sequence `Verify` runs) gets handlers
//! and stores of its own, as upstream builds its Layer per order.

use alchemy_domain_test::host::{Host, block_on};
use alchemy_domain_test::projection::{Projection, Projects};
use alchemy_domain_test::query::{Answers, Ask, Query};
use alchemy_domain_test::saga::{Executes, Saga, SagaStatus, Signal};
use alchemy_domain_test::story::any_order;
use alchemy_domain_test::stream::StreamWrites;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Defect, Effects, Envelope, Exit, Fold, Handles, InMemory,
    Invariant, Message, Model, Policy, Reacts, Story, Trigger, Verify, act, rule, story,
};
use std::cell::{Cell, RefCell};
use std::convert::Infallible;
use std::rc::Rc;
use std::time::Duration;

/// A desk that opens once.
#[derive(Debug, Block)]
pub(crate) struct Desk;
#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum DeskEvent {
    Opened,
}
impl Aggregate for Desk {
    type State = bool;
    type Event = DeskEvent;
    type Commands = Open;
    fn evolve(_: bool, _: &DeskEvent, _: &Envelope<'_>) -> bool {
        true
    }
    fn invariants() -> Vec<Invariant<bool>> {
        vec![Invariant::new("Opens", rule!(|_| true))]
    }
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(crate) struct Open {
    pub id: String,
}
impl Handles<Open> for Desk {
    fn target(command: &Open) -> String {
        command.id.clone()
    }
    fn decide(_: &bool, _: &Open, _: &Cx<'_>) -> Result<Vec<DeskEvent>, Infallible> {
        Ok(vec![DeskEvent::Opened])
    }
    fn reply(_: &bool, _: &Open) {}
}

/// One book every desk notes its opening in.
#[derive(Debug, Block)]
pub(crate) struct Book;
#[derive(Clone, Debug, PartialEq, Message)]
pub(crate) enum BookEvent {
    Noted { by: String },
}
impl Aggregate for Book {
    type State = ();
    type Event = BookEvent;
    type Commands = Note;
    fn evolve((): (), _: &BookEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(crate) struct Note {
    pub by: String,
}
impl Handles<Note> for Book {
    fn target(_: &Note) -> String {
        "all".to_string()
    }
    fn decide((): &(), note: &Note, _: &Cx<'_>) -> Result<Vec<BookEvent>, Infallible> {
        Ok(vec![BookEvent::Noted { by: note.by.clone() }])
    }
    fn reply((): &(), _: &Note) {}
}

/// Two policies note each opening: two writers to one stream, so a story
/// explores both orders.
macro_rules! noter {
    ($name:ident) => {
        #[derive(Debug, Default, Policy)]
        #[policy(sources(Desk))]
        pub(crate) struct $name;
        impl Reacts<Desk> for $name {
            async fn react(&self, cx: Effects, _: Trigger<Desk>) {
                let _ = cx.send(Note { by: stringify!($name).to_string() }).await;
            }
        }
    };
}
noter!(First);
noter!(Second);

/// What the book's projection writes: each note's stream and number, once.
#[derive(Debug, Default)]
pub(crate) struct Rows(RefCell<Vec<String>>);

/// Writes each note into its store, and refuses an input it already holds.
#[derive(Debug, Projection)]
#[projection(sources(Book))]
pub(crate) struct Notes {
    pub rows: Rc<Rows>,
}
impl Projects<Book> for Notes {
    fn project(&self, input: &Fold<'_, Book>, _: &mut StreamWrites) -> Result<(), Defect> {
        let row = format!("{}#{}", input.envelope.stream, input.envelope.seq);
        let mut rows = self.rows.0.borrow_mut();
        if rows.contains(&row) {
            return Err(Defect::new(format!("{row} is already written")));
        }
        rows.push(row);
        Ok(())
    }
}

/// How many notes the store holds.
#[derive(Debug, Query)]
#[query(output = usize)]
pub(crate) struct NoteCount;

/// Counts the notes in the run's store.
#[derive(Debug)]
pub(crate) struct CountedNotes {
    pub rows: Rc<Rows>,
}
impl Answers<NoteCount> for CountedNotes {
    fn answer(&self, (): &(), _: &Ask<'_>) -> Exit<usize, Infallible> {
        Exit::Success(self.rows.0.borrow().len())
    }
}

/// The desks, counting how often the model builds its projection.
fn in_memory(builds: &Rc<Cell<usize>>) -> InMemory {
    let built = builds.clone();
    InMemory::new(
        Model::builder("Desks")
            .aggregate(Desk)
            .aggregate(Book)
            .policy(|_| First)
            .policy(|_| Second)
            .projection(move |resources| {
                built.set(built.get() + 1);
                Notes { rows: resources.shared() }
            })
            .query(NoteCount, |resources| CountedNotes { rows: resources.shared() })
            .build()
            .unwrap(),
    )
}

#[test]
#[story]
fn each_order_a_story_explores_writes_a_store_of_its_own() {
    let builds = Rc::default();
    let story = in_memory(&builds);
    assert_eq!(builds.get(), 0, "declaring the projection built none");
    Story::new()
        .when(Open { id: "d-1" })
        .then(&Desk::at("d-1"), [DeskEvent::Opened])
        .then(
            &Book::at("all"),
            [any_order([BookEvent::Noted { by: "First" }, BookEvent::Noted { by: "Second" }])],
        )
        .query(NoteCount, (), 2)
        .resource::<Rows>(|rows| {
            *rows.0.borrow() == ["Book/all#1".to_string(), "Book/all#2".to_string()]
        })
        .check_on(&story);
    // Once for each of the two orders.
    assert_eq!(builds.get(), 2);
}

/// Notes how many openings it saw, in a field of its own: a policy that
/// keeps state.
#[derive(Debug, Default, Policy)]
#[policy(sources(Desk))]
pub(crate) struct Counting {
    seen: Cell<u32>,
}
impl Reacts<Desk> for Counting {
    async fn react(&self, cx: Effects, _: Trigger<Desk>) {
        self.seen.set(self.seen.get() + 1);
        let by = format!("Counting, opening {}", self.seen.get());
        let _ = cx.send(Note { by }).await;
    }
}

#[test]
#[story]
fn a_policy_is_built_afresh_for_each_run_and_never_to_declare_it() {
    let built = Rc::new(Cell::new(0));
    let counted = built.clone();
    let in_memory = InMemory::new(
        Model::builder("Counted")
            .aggregate(Desk)
            .aggregate(Book)
            .policy(|_| First)
            .policy(move |_| {
                counted.set(counted.get() + 1);
                Counting::default()
            })
            .build()
            .unwrap(),
    );
    assert_eq!(built.get(), 0, "declaring it built one");
    // Two writers to the book: the story runs both orders, and in each the
    // policy has seen exactly one opening, the run's own.
    let scenario = || {
        Story::new().when(Open { id: "d-1" }).then(&Desk::at("d-1"), [DeskEvent::Opened]).then(
            &Book::at("all"),
            [any_order([
                BookEvent::Noted { by: "First" },
                BookEvent::Noted { by: "Counting, opening 1" },
            ])],
        )
    };
    scenario().check_on(&in_memory);
    // One for each of its two orders.
    assert_eq!(built.get(), 2);
    // Another story of the same model builds its own again.
    scenario().check_on(&in_memory);
    assert_eq!(built.get(), 4);
}

#[test]
#[story]
fn each_sequence_verify_runs_writes_a_store_of_its_own() {
    Verify::new(&in_memory(&Rc::default()))
        .commands([act(Open { id: "d-1" })])
        .walks(4, 2)
        .run()
        .expect("no sequence sees another's rows");
}

#[test]
#[story]
fn a_resource_no_handler_shares_fails_the_step() {
    let failure = Story::new()
        .resource::<String>(|_| true)
        .outcome_on(&in_memory(&Rc::default()))
        .expect_err("no handler takes a String");
    assert_eq!(failure.reason(), "Resource: no handler of the model shares a String");
}

#[test]
#[story]
fn a_resource_that_fails_its_check_fails_the_step() {
    let failure = Story::new()
        .when(Open { id: "d-1" })
        .resource::<Rows>(|rows| rows.0.borrow().is_empty())
        .outcome_on(&in_memory(&Rc::default()))
        .expect_err("the notes are written");
    assert_eq!(failure.reason(), "Resource: Rows does not pass the check");
}

/// A value a run holds while it lives: it counts itself out when dropped.
#[derive(Debug)]
pub(crate) struct Lease(Rc<Cell<i64>>);
impl Drop for Lease {
    fn drop(&mut self) {
        self.0.set(self.0.get() - 1);
    }
}

/// No step sends it: a saga waiting for it waits past the end of every story.
#[derive(Debug, Signal)]
pub(crate) struct Unsent;

/// Waits for a signal no step sends.
#[derive(Debug, Saga)]
pub(crate) struct Waits;

/// Runs `Waits`, holding its run's lease (only for its drop): the waiting
/// run's future holds the run, and the run holds it.
#[derive(Debug)]
pub(crate) struct LeasedWait {
    _lease: Rc<Lease>,
}
impl Executes<Waits> for LeasedWait {
    async fn run(&self, cx: Effects, _: String, (): ()) -> Result<(), Infallible> {
        cx.wait_for(Unsent, Duration::from_hours(24)).await;
        Ok(())
    }
}

/// Starts a waiting run for each desk that opens.
#[derive(Debug, Policy)]
#[policy(sources(Desk))]
pub(crate) struct StartWaiting;
impl Reacts<Desk> for StartWaiting {
    async fn react(&self, cx: Effects, trigger: Trigger<Desk>) {
        cx.start(Waits, trigger.source.id(), ()).await;
    }
}

/// A model whose runs each hold a lease counted in `live`.
fn waiting(live: &Rc<Cell<i64>>) -> InMemory {
    let live = live.clone();
    InMemory::new(
        Model::builder("Waiting")
            .aggregate(Desk)
            .policy(|_| StartWaiting)
            .saga(Waits, move |resources| {
                let live = live.clone();
                LeasedWait {
                    _lease: resources.shared_with(|| {
                        live.set(live.get() + 1);
                        Lease(live)
                    }),
                }
            })
            .build()
            .unwrap(),
    )
}

#[test]
#[story]
fn a_run_that_ends_with_a_saga_still_waiting_lets_go_of_what_it_built() {
    let live = Rc::new(Cell::new(0));
    Story::new()
        .when(Open { id: "d-1" })
        .then(&Desk::at("d-1"), [DeskEvent::Opened])
        .saga(Waits, "d-1", SagaStatus::Running)
        .check_on(&waiting(&live));
    assert_eq!(live.get(), 0, "the run's resources are dropped with it");
    Verify::new(&waiting(&live))
        .commands([act(Open { id: "d-1" })])
        .walks(4, 2)
        .run()
        .expect("nothing to break");
    assert_eq!(live.get(), 0, "each sequence's resources are dropped with it");
}

/// Holds a lease of its own while it waits for a signal no one sends: only
/// its run's future holds that one.
#[derive(Debug, Saga)]
pub(crate) struct HoldsWhileWaiting;

/// Runs `HoldsWhileWaiting`, counting its runs' leases in `waiting`, and
/// holding its model run's lease.
#[derive(Debug)]
pub(crate) struct Holder {
    waiting: Rc<Cell<i64>>,
    _lease: Rc<Lease>,
}
impl Executes<HoldsWhileWaiting> for Holder {
    async fn run(&self, cx: Effects, _: String, (): ()) -> Result<(), Infallible> {
        self.waiting.set(self.waiting.get() + 1);
        let _held = Lease(self.waiting.clone());
        cx.wait(Unsent).await;
        Ok(())
    }
}

/// A model whose run holds a lease counted in `built`, and whose saga runs
/// each hold one counted in `waiting`.
fn holding(waiting: &Rc<Cell<i64>>, built: &Rc<Cell<i64>>) -> Model {
    let (waiting, built) = (waiting.clone(), built.clone());
    Model::builder("Holding")
        .aggregate(Desk)
        .saga(HoldsWhileWaiting, move |resources| {
            let built = built.clone();
            Holder {
                waiting: waiting.clone(),
                _lease: resources.shared_with(|| {
                    built.set(built.get() + 1);
                    Lease(built)
                }),
            }
        })
        .build()
        .unwrap()
}

#[test]
fn a_host_dropped_with_a_saga_still_waiting_lets_go_of_what_its_run_held() {
    let (waiting, built) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let host = Host::builder(holding(&waiting, &built)).build().unwrap();
    host.start(HoldsWhileWaiting, "h-1", ()).unwrap();
    block_on(host.settle()).unwrap();
    assert_eq!(host.status(HoldsWhileWaiting, "h-1").unwrap(), SagaStatus::Running);
    assert_eq!((waiting.get(), built.get()), (1, 1), "the run waits, holding both");
    drop(host);
    assert_eq!(
        (waiting.get(), built.get()),
        (0, 0),
        "the waiting run's future and the run's resources are dropped with the host"
    );
}
