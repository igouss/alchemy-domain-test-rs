//! A policy over bookings runs under the keys and routes it names, and the
//! triggers for one key run in order, whatever instance they come from.

use alchemy_domain_test::story::{After, WhiteBox};
use alchemy_domain_test::view::To;
use alchemy_domain_test::{
    Aggregate, Block, Command, Cx, Effects, Envelope, Handles, InMemory, Message, Model, Policy,
    Reacts, Story, Trigger, story,
};
use std::convert::Infallible;

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum BookingEvent {
    Booked { org: String, guest: Option<String> },
}

#[derive(Block)]
pub(super) struct Booking;

impl Aggregate for Booking {
    type State = ();
    type Event = BookingEvent;
    type Commands = Book;
    fn evolve((): (), _: &BookingEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct Book {
    pub id: String,
    pub org: String,
    pub guest: Option<String>,
}

impl Handles<Book> for Booking {
    fn target(command: &Book) -> String {
        command.id.clone()
    }
    fn decide((): &(), cmd: &Book, _: &Cx<'_>) -> Result<Vec<BookingEvent>, Infallible> {
        Ok(vec![BookingEvent::Booked { org: cmd.org.clone(), guest: cmd.guest.clone() }])
    }
    fn reply((): &(), _: &Book) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub(super) enum FeedEvent {
    Noted { booking: String, route: Option<String> },
}

/// A feed per org (or per guest).
#[derive(Block)]
pub(super) struct Feed;

impl Aggregate for Feed {
    type State = ();
    type Event = FeedEvent;
    type Commands = (Note, BookTwo);
    fn evolve((): (), _: &FeedEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct Note {
    pub feed: String,
    pub booking: String,
    pub route: Option<String>,
}

impl Handles<Note> for Feed {
    fn target(command: &Note) -> String {
        command.feed.clone()
    }
    fn decide((): &(), cmd: &Note, _: &Cx<'_>) -> Result<Vec<FeedEvent>, Infallible> {
        Ok(vec![FeedEvent::Noted { booking: cmd.booking.clone(), route: cmd.route.clone() }])
    }
    fn reply((): &(), _: &Note) {}
}

/// Notes each booking on its org's feed, and on its guest's when it has one.
#[derive(Policy)]
#[policy(sources(Booking))]
pub(super) struct NoteBookings;

impl Reacts<Booking> for NoteBookings {
    fn keys(trigger: &Trigger<Booking>) -> Vec<To> {
        let BookingEvent::Booked { org, guest } = &trigger.event;
        let mut keys = vec![To::route("org", org.clone())];
        keys.extend(guest.iter().map(|guest| To::route("guest", guest.clone())));
        keys
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Booking>) {
        let _ = cx
            .send(Note {
                feed: trigger.key.clone(),
                booking: trigger.source.id().into(),
                route: trigger.route.map(String::from),
            })
            .await;
    }
}

fn in_memory() -> InMemory {
    InMemory::new(
        Model::builder("Bookings")
            .aggregate(Booking)
            .aggregate(Feed)
            .policy(|_| NoteBookings)
            .build()
            .unwrap(),
    )
}

fn book(id: &str, org: &str, guest: Option<&str>) -> Book {
    Book { id: id.into(), org: org.into(), guest: guest.map(String::from) }
}

fn noted(booking: &str, route: &str) -> FeedEvent {
    FeedEvent::Noted { booking: booking.into(), route: Some(route.into()) }
}

#[test]
#[story]
fn a_policy_runs_under_the_keys_and_routes_it_names() {
    let (b1, acme, sam) = (Booking::at("b-1"), Feed::at("acme"), Feed::at("sam"));
    Story::new()
        .when(book("b-1", "acme", Some("sam")))
        .then(&b1, [BookingEvent::Booked { org: "acme", guest: Some("sam") }])
        .then(&acme, [noted("b-1", "org")])
        .then(&sam, [noted("b-1", "guest")])
        .check_on(&in_memory());
}

/// Books two bookings for one org at once (one turn, two sends).
#[derive(Clone, Debug, PartialEq, Message, Command)]
pub(super) struct BookTwo {
    pub org: String,
}

impl Handles<BookTwo> for Feed {
    fn target(command: &BookTwo) -> String {
        command.org.clone()
    }
    fn decide((): &(), _: &BookTwo, _: &Cx<'_>) -> Result<Vec<FeedEvent>, Infallible> {
        Ok(vec![FeedEvent::Noted { booking: "two".into(), route: None }])
    }
    fn reply((): &(), _: &BookTwo) {}
}

#[derive(Policy)]
#[policy(sources(Feed))]
pub(super) struct FanOut;

impl Reacts<Feed> for FanOut {
    fn reacts_to(event: &FeedEvent) -> bool {
        matches!(event, FeedEvent::Noted { route: None, .. })
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Feed>) {
        let org = trigger.source.id();
        let _ = cx.send(book("b-1", org, None)).await;
        let _ = cx.send(book("b-2", org, None)).await;
    }
}

/// `NoteBookings` without its keys: in order per booking only.
#[derive(Policy)]
#[policy(name = "NoteBookings", sources(Booking))]
pub(super) struct NoteBookingsByInstance;

impl Reacts<Booking> for NoteBookingsByInstance {
    async fn react(&self, cx: Effects, trigger: Trigger<Booking>) {
        let BookingEvent::Booked { org, .. } = &trigger.event;
        let _ = cx
            .send(Note {
                feed: org.clone(),
                booking: trigger.source.id().into(),
                route: Some("org".into()),
            })
            .await;
    }
}

/// The bookings, their feed keyed by the org or by the instance, and the
/// story of two bookings fanned out to it.
#[story]
fn fanned(keyed: bool) -> (InMemory, Story<WhiteBox, After<BookTwo>>) {
    let model = Model::builder("Bookings").aggregate(Booking).aggregate(Feed).policy(|_| FanOut);
    let model = if keyed {
        model.policy(|_| NoteBookings)
    } else {
        model.policy(|_| NoteBookingsByInstance)
    };
    let acme = Feed::at("acme");
    let booked = BookingEvent::Booked { org: "acme", guest: None };
    let story = Story::new()
        .when(BookTwo { org: "acme" })
        .then(&Booking::at("b-1"), [booked.clone()])
        .then(&Booking::at("b-2"), [booked])
        .then(
            &acme,
            [
                FeedEvent::Noted { booking: "two", route: None },
                noted("b-1", "org"),
                noted("b-2", "org"),
            ],
        );
    (InMemory::new(model.build().unwrap()), story)
}

#[test]
fn triggers_for_one_key_run_in_order_whatever_instance_they_come_from() {
    // Two bookings on two instances for one org: keyed by the org, their
    // reactions run in turn, so the feed has them in the order they were booked.
    let (bookings, story) = fanned(true);
    story.check_on(&bookings);
    // Keyed by instance, the reactions write the feed in either order.
    let (bookings, story) = fanned(false);
    let failed = story.outcome_on(&bookings).expect_err("another order is explored");
    assert_eq!(
        failed.reason(),
        "Then: on Feed/acme\n  expected [Noted { booking: \"two\", route: None }, Noted { booking: \"b-1\", route: Some(\"org\") }, Noted { booking: \"b-2\", route: Some(\"org\") }]\n  actual   [Noted { booking: \"two\", route: None }, Noted { booking: \"b-2\", route: Some(\"org\") }, Noted { booking: \"b-1\", route: Some(\"org\") }]\n  The same events, in another order. 3 different commands wrote them in step 1; if the model does not order them, wrap them in any_order(...)\n  in another order of concurrent work: policy NoteBookings ← Booked (Booking/b-2#1) ran before policy NoteBookings ← Booked (Booking/b-1#1)"
    );
}

/// Books b-1 twice over, for two guests, once an org's feed is noted.
#[derive(Policy)]
#[policy(sources(Feed))]
pub(super) struct BookTwiceOver;

impl Reacts<Feed> for BookTwiceOver {
    fn reacts_to(event: &FeedEvent) -> bool {
        matches!(event, FeedEvent::Noted { route: None, .. })
    }
    async fn react(&self, cx: Effects, trigger: Trigger<Feed>) {
        let org = trigger.source.id();
        let _ = cx.send(book("b-1", org, Some("first"))).await;
        let _ = cx.send(book("b-1", org, Some("second"))).await;
    }
}

/// Notes each booking's guest on its org's feed, keyed by its instance.
#[derive(Policy)]
#[policy(sources(Booking))]
pub(super) struct NoteGuests;

impl Reacts<Booking> for NoteGuests {
    async fn react(&self, cx: Effects, trigger: Trigger<Booking>) {
        let BookingEvent::Booked { org, guest } = trigger.event;
        let _ = cx
            .send(Note {
                feed: org,
                booking: guest.unwrap_or_default(),
                route: Some("guest".into()),
            })
            .await;
    }
}

#[test]
#[story]
fn one_instances_triggers_run_in_order_by_default() {
    let model = Model::builder("Bookings")
        .aggregate(Booking)
        .aggregate(Feed)
        .policy(|_| BookTwiceOver)
        .policy(|_| NoteGuests)
        .build()
        .unwrap();
    Story::new()
        .when(BookTwo { org: "acme" })
        .then(
            &Booking::at("b-1"),
            [
                BookingEvent::Booked { org: "acme", guest: Some("first") },
                BookingEvent::Booked { org: "acme", guest: Some("second") },
            ],
        )
        .then(
            &Feed::at("acme"),
            [
                FeedEvent::Noted { booking: "two", route: None },
                noted("first", "guest"),
                noted("second", "guest"),
            ],
        )
        .check_on(&InMemory::new(model));
}
