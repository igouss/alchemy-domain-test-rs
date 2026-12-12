//! Blocks keyed by a value that is no aggregate's id (upstream's Key.test.ts): a view, stream,
//! projection and policy keyed by the org id that tours belong to, with no Org aggregate.

use alchemy_domain_test::prelude::*;
use alchemy_domain_test::projection::{Input, StreamWrites};

#[derive(Clone, Debug, PartialEq, Message)]
pub enum TourEvent {
    TourBooked { org_id: String, unit: String },
    TourCancelled { org_id: String },
}

impl TourEvent {
    fn org_id(&self) -> &str {
        match self {
            TourEvent::TourBooked { org_id, .. } | TourEvent::TourCancelled { org_id } => org_id,
        }
    }
}

#[derive(Debug)]
pub struct Tour;
impl Aggregate for Tour {
    const NAME: &'static str = "Tour";
    type State = ();
    type Event = TourEvent;
    type Commands = (BookTour, CancelTour);
    fn evolve((): (), _: &TourEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct BookTour {
    pub id: String,
    pub org_id: String,
    pub unit: String,
}
impl Command for BookTour {
    const NAME: &'static str = "BookTour";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}
impl Handles<BookTour> for Tour {
    fn target(command: &BookTour) -> String {
        command.id.clone()
    }
    fn decide((): &(), cmd: &BookTour, _: &Cx<'_>) -> Result<Vec<TourEvent>, Never> {
        Ok(vec![TourEvent::TourBooked { org_id: cmd.org_id.clone(), unit: cmd.unit.clone() }])
    }
    fn reply((): &(), _: &BookTour) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct CancelTour {
    pub id: String,
    pub org_id: String,
}
impl Command for CancelTour {
    const NAME: &'static str = "CancelTour";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}
impl Handles<CancelTour> for Tour {
    fn target(command: &CancelTour) -> String {
        command.id.clone()
    }
    fn decide((): &(), cmd: &CancelTour, _: &Cx<'_>) -> Result<Vec<TourEvent>, Never> {
        Ok(vec![TourEvent::TourCancelled { org_id: cmd.org_id.clone() }])
    }
    fn reply((): &(), _: &CancelTour) {}
}

/// An org's open tours, each with its unit, in the order they were booked.
#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Schedule {
    pub org: String,
    pub tours: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct ScheduleChanged {
    pub open: usize,
}

/// One key per org: the org's open tours.
#[derive(Debug)]
pub struct OrgSchedule;
impl View for OrgSchedule {
    const NAME: &'static str = "OrgSchedule";
    type State = Schedule;
    type Event = ScheduleChanged;
    type Context = ();
    type Rejection = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Tour>();
    }
}
impl Folds<Tour> for OrgSchedule {
    fn keys(_: &Ref<Tour>, event: &TourEvent, (): &()) -> Vec<To> {
        vec![To::key(event.org_id())]
    }
    fn fold(mut schedule: Schedule, fold: &Fold<'_, Tour>) -> Schedule {
        let tour = fold.source.id();
        match fold.event {
            TourEvent::TourBooked { unit, .. } => {
                schedule.org = fold.key.to_string();
                schedule.tours.push((tour.to_string(), unit.clone()));
            }
            TourEvent::TourCancelled { .. } => schedule.tours.retain(|(id, _)| id != tour),
        }
        schedule
    }
    fn emit(_: &Fold<'_, Tour>, _: &Schedule, after: &Schedule) -> Vec<ScheduleChanged> {
        vec![ScheduleChanged { open: after.tours.len() }]
    }
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Busy {
    pub org: String,
    pub busy: bool,
}

/// Keyed as `OrgSchedule` is, so it follows its keys as they are.
#[derive(Debug)]
pub struct OrgBusy;
impl View for OrgBusy {
    const NAME: &'static str = "OrgBusy";
    type State = Busy;
    type Event = Never;
    type Context = ();
    type Rejection = Never;
    fn sources(sources: &mut ViewSources<Self>) {
        sources.from::<Emitted<OrgSchedule>>();
    }
}
impl Folds<Emitted<OrgSchedule>> for OrgBusy {
    fn fold(_: Busy, fold: &Fold<'_, Emitted<OrgSchedule>>) -> Busy {
        Busy { org: fold.source.id().to_string(), busy: fold.event.open >= 2 }
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct FeedItem {
    pub tour: String,
    pub unit: String,
}

/// One ordered log per org.
#[derive(Debug)]
pub struct OrgFeed;
impl Stream for OrgFeed {
    const NAME: &'static str = "OrgFeed";
    type Event = FeedItem;
    type Context = ();
    type Rejection = Never;
}

/// Writes each org's feed, one org at a time.
#[derive(Debug)]
pub struct OrgFeedWriter;
impl Projection for OrgFeedWriter {
    const NAME: &'static str = "OrgFeedWriter";
    fn sources(sources: &mut ProjectionSources<Self>) {
        sources.from::<Tour>().writes::<OrgFeed>();
    }
}
impl Projects<Tour> for OrgFeedWriter {
    const ON: Variants<TourEvent> = variants![TourEvent::TourBooked];

    fn keys(_: &Ref<Tour>, event: &TourEvent, (): &()) -> Vec<To> {
        vec![To::key(event.org_id())]
    }
    fn project(&self, input: &Input<'_, Tour>, writes: &mut StreamWrites) -> Result<(), Defect> {
        if let TourEvent::TourBooked { unit, .. } = input.event {
            let unit = format!("{}:{unit}", input.key);
            writes.append(OrgFeed, FeedItem { tour: input.source.id().to_string(), unit });
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum BoardEvent {
    Noted { tour: String },
}

#[derive(Clone, Debug, Default, PartialEq, Message)]
pub struct Notes {
    pub notes: Vec<String>,
}

/// An org's bookings, as notes. Its ids are org ids.
#[derive(Debug)]
pub struct Board;
impl Aggregate for Board {
    const NAME: &'static str = "Board";
    type State = Notes;
    type Event = BoardEvent;
    type Commands = Note;
    fn evolve(mut board: Notes, event: &BoardEvent, _: &Envelope<'_>) -> Notes {
        let BoardEvent::Noted { tour } = event;
        board.notes.push(tour.clone());
        board
    }
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Note {
    pub id: String,
    pub tour: String,
}
impl Command for Note {
    const NAME: &'static str = "Note";
    type Rejection = Never;
    type Reply = ();
    type Context = ();
}
impl Handles<Note> for Board {
    fn target(command: &Note) -> String {
        command.id.clone()
    }
    fn decide(_: &Notes, cmd: &Note, _: &Cx<'_>) -> Result<Vec<BoardEvent>, Never> {
        Ok(vec![BoardEvent::Noted { tour: cmd.tour.clone() }])
    }
    fn reply(_: &Notes, _: &Note) {}
}

/// Runs in each org's order: a policy keyed by the org id.
#[derive(Debug)]
pub struct NoteBookings;
impl Policy for NoteBookings {
    const NAME: &'static str = "NoteBookings";
    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Tour>();
    }
}
impl Reacts<Tour> for NoteBookings {
    fn reacts_to(event: &TourEvent) -> bool {
        matches!(event, TourEvent::TourBooked { .. })
    }
    fn keys(trigger: &Trigger<Tour>) -> Vec<To> {
        vec![To::key(trigger.event.org_id())]
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Tour>) {
        let _ = cx.send(Note { id: trigger.key, tour: trigger.source.id().to_string() }).await;
    }
}

fn tours() -> InMemory {
    InMemory::new(
        Model::builder("Tours")
            .aggregate(Tour)
            .aggregate(Board)
            .view(OrgSchedule)
            .view(OrgBusy)
            .projection(|_| OrgFeedWriter)
            .stream(OrgFeed)
            .policy(|_| NoteBookings)
            .build()
            .unwrap(),
    )
}

/// Upstream: Key.test.ts "folds every aggregate's events into the org they name"
#[test]
#[story]
fn folds_every_aggregate_s_events_into_the_org_they_name() {
    Story::new()
        .when(BookTour { id: "t-1", org_id: "acme", unit: "1A" })
        .then(&Tour::at("t-1"), [TourEvent::TourBooked { org_id: "acme", unit: "1A" }])
        .when(BookTour { id: "t-2", org_id: "acme", unit: "2B" })
        .then(&Tour::at("t-2"), [TourEvent::TourBooked { org_id: "acme", unit: "2B" }])
        .when(BookTour { id: "t-3", org_id: "globex", unit: "9Z" })
        .then(&Tour::at("t-3"), [TourEvent::TourBooked { org_id: "globex", unit: "9Z" }])
        .when(CancelTour { id: "t-1", org_id: "acme" })
        .then(&Tour::at("t-1"), [TourEvent::TourCancelled { org_id: "acme" }])
        .view(OrgSchedule, "acme", Schedule { org: "acme", tours: [("t-2", "2B")] })
        .view(OrgSchedule, "globex", Schedule { org: "globex", tours: [("t-3", "9Z")] })
        .view_none(OrgSchedule, "initech")
        .emitted(
            OrgSchedule,
            "acme",
            [ScheduleChanged { open: 1 }, ScheduleChanged { open: 2 }, ScheduleChanged { open: 1 }],
        )
        .then(
            &Board::at("acme"),
            [BoardEvent::Noted { tour: "t-1" }, BoardEvent::Noted { tour: "t-2" }],
        )
        .then(&Board::at("globex"), [BoardEvent::Noted { tour: "t-3" }])
        .check_on(&tours());
}

/// Upstream: Key.test.ts "a view keyed by the same schema follows it without keyOf"
#[test]
#[story]
fn a_view_keyed_by_the_same_key_follows_it_without_keys() {
    Story::new()
        .when(BookTour { id: "t-1", org_id: "acme", unit: "1A" })
        .then(&Tour::at("t-1"), [TourEvent::TourBooked { org_id: "acme", unit: "1A" }])
        .view(OrgBusy, "acme", Busy { org: "acme", busy: false })
        .when(BookTour { id: "t-2", org_id: "acme", unit: "2B" })
        .then(&Tour::at("t-2"), [TourEvent::TourBooked { org_id: "acme", unit: "2B" }])
        .view(OrgBusy, "acme", Busy { org: "acme", busy: true })
        .view_none(OrgBusy, "globex")
        .then(
            &Board::at("acme"),
            [BoardEvent::Noted { tour: "t-1" }, BoardEvent::Noted { tour: "t-2" }],
        )
        .check_on(&tours());
}

/// Upstream: Key.test.ts "a projection keyed by the schema writes a stream keyed by it"
#[test]
#[story]
fn a_projection_keyed_by_a_value_writes_a_stream_keyed_by_it() {
    Story::new()
        .when(BookTour { id: "t-1", org_id: "acme", unit: "1A" })
        .then(&Tour::at("t-1"), [TourEvent::TourBooked { org_id: "acme", unit: "1A" }])
        .when(BookTour { id: "t-3", org_id: "globex", unit: "9Z" })
        .then(&Tour::at("t-3"), [TourEvent::TourBooked { org_id: "globex", unit: "9Z" }])
        .when(BookTour { id: "t-2", org_id: "acme", unit: "2B" })
        .then(&Tour::at("t-2"), [TourEvent::TourBooked { org_id: "acme", unit: "2B" }])
        .streamed(
            OrgFeed,
            "acme",
            [FeedItem { tour: "t-1", unit: "acme:1A" }, FeedItem { tour: "t-2", unit: "acme:2B" }],
        )
        .streamed(OrgFeed, "globex", [FeedItem { tour: "t-3", unit: "globex:9Z" }])
        .then(
            &Board::at("acme"),
            [BoardEvent::Noted { tour: "t-1" }, BoardEvent::Noted { tour: "t-2" }],
        )
        .then(&Board::at("globex"), [BoardEvent::Noted { tour: "t-3" }])
        .check_on(&tours());
}

/// Upstream: Key.test.ts "a policy keyed by the schema gets the value as its key"
#[test]
#[story]
fn a_policy_keyed_by_a_value_gets_the_value_as_its_key() {
    Story::new()
        .when(BookTour { id: "t-1", org_id: "acme", unit: "1A" })
        .then(&Tour::at("t-1"), [TourEvent::TourBooked { org_id: "acme", unit: "1A" }])
        .when(BookTour { id: "t-2", org_id: "acme", unit: "2B" })
        .then(&Tour::at("t-2"), [TourEvent::TourBooked { org_id: "acme", unit: "2B" }])
        .then(
            &Board::at("acme"),
            [BoardEvent::Noted { tour: "t-1" }, BoardEvent::Noted { tour: "t-2" }],
        )
        .state(&Board::at("acme"), Notes { notes: ["t-1", "t-2"] })
        .check_on(&tours());
}
