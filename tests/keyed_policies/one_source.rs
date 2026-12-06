//! A policy over bookings runs under the keys and routes it names, and the
//! triggers for one key run in order, whatever instance they come from.

use alchemy_domain_test::prelude::*;
use alchemy_domain_test::story::Scenario;

#[derive(Clone, Debug, PartialEq, Message)]
pub enum BookingEvent {
    Booked { org: String, guest: Option<String> },
}

pub struct Booking;

impl Aggregate for Booking {
    const NAME: &'static str = "Booking";
    type State = ();
    type Event = BookingEvent;
    type Commands = Book;
    fn evolve((): (), _: &BookingEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Book {
    pub id: String,
    pub org: String,
    pub guest: Option<String>,
}

impl Command for Book {
    const NAME: &'static str = "Book";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Book> for Booking {
    fn target(command: &Book) -> String {
        command.id.clone()
    }
    fn decide((): &(), cmd: &Book, _: &Cx<'_>) -> Result<Vec<BookingEvent>, Never> {
        Ok(vec![BookingEvent::Booked {
            org: cmd.org.clone(),
            guest: cmd.guest.clone(),
        }])
    }
    fn reply((): &(), _: &Book) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub enum FeedEvent {
    Noted {
        booking: String,
        route: Option<String>,
    },
}

/// A feed per org (or per guest).
pub struct Feed;

impl Aggregate for Feed {
    const NAME: &'static str = "Feed";
    type State = ();
    type Event = FeedEvent;
    type Commands = (Note, BookTwo);
    fn evolve((): (), _: &FeedEvent, _: &Envelope<'_>) {}
}

#[derive(Clone, Debug, PartialEq, Message)]
pub struct Note {
    pub feed: String,
    pub booking: String,
    pub route: Option<String>,
}

impl Command for Note {
    const NAME: &'static str = "Note";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<Note> for Feed {
    fn target(command: &Note) -> String {
        command.feed.clone()
    }
    fn decide((): &(), cmd: &Note, _: &Cx<'_>) -> Result<Vec<FeedEvent>, Never> {
        Ok(vec![FeedEvent::Noted {
            booking: cmd.booking.clone(),
            route: cmd.route.clone(),
        }])
    }
    fn reply((): &(), _: &Note) {}
}

/// Notes each booking on its org's feed, and on its guest's when it has one.
#[derive(Default)]
pub struct NoteBookings;

impl Policy for NoteBookings {
    const NAME: &'static str = "NoteBookings";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Booking>();
    }
}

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

fn story() -> Story {
    Story::new(
        Model::builder("Bookings")
            .aggregate::<Booking>()
            .aggregate::<Feed>()
            .policy::<NoteBookings>()
            .build()
            .unwrap(),
    )
}

fn book(id: &str, org: &str, guest: Option<&str>) -> Book {
    Book {
        id: id.into(),
        org: org.into(),
        guest: guest.map(String::from),
    }
}

fn noted(booking: &str, route: &str) -> FeedEvent {
    FeedEvent::Noted {
        booking: booking.into(),
        route: Some(route.into()),
    }
}

#[test]
fn a_policy_runs_under_the_keys_and_routes_it_names() {
    let (b1, acme, sam) = (Booking::at("b-1"), Feed::at("acme"), Feed::at("sam"));
    story()
        .scenario()
        .when(book("b-1", "acme", Some("sam")))
        .then(
            &b1,
            [BookingEvent::Booked {
                org: "acme".into(),
                guest: Some("sam".into()),
            }],
        )
        .then(&acme, [noted("b-1", "org")])
        .then(&sam, [noted("b-1", "guest")])
        .check();
}

/// Books two bookings for one org at once (one turn, two sends).
#[derive(Clone, Debug, PartialEq, Message)]
pub struct BookTwo {
    pub org: String,
}

impl Command for BookTwo {
    const NAME: &'static str = "BookTwo";
    type Rejection = Never;
    type Reply = ();
}

impl Handles<BookTwo> for Feed {
    fn target(command: &BookTwo) -> String {
        command.org.clone()
    }
    fn decide((): &(), _: &BookTwo, _: &Cx<'_>) -> Result<Vec<FeedEvent>, Never> {
        Ok(vec![FeedEvent::Noted {
            booking: "two".into(),
            route: None,
        }])
    }
    fn reply((): &(), _: &BookTwo) {}
}

#[derive(Default)]
pub struct FanOut;

impl Policy for FanOut {
    const NAME: &'static str = "FanOut";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Feed>();
    }
}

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
#[derive(Default)]
pub struct NoteBookingsByInstance;

impl Policy for NoteBookingsByInstance {
    const NAME: &'static str = "NoteBookings";

    fn sources(sources: &mut PolicySources<Self>) {
        sources.from::<Booking>();
    }
}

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

fn fanned(keyed: bool) -> Scenario<impl Sized> {
    let model = Model::builder("Bookings")
        .aggregate::<Booking>()
        .aggregate::<Feed>()
        .policy::<FanOut>();
    let model = if keyed {
        model.policy::<NoteBookings>()
    } else {
        model.policy::<NoteBookingsByInstance>()
    };
    let acme = Feed::at("acme");
    let booked = BookingEvent::Booked {
        org: "acme".into(),
        guest: None,
    };
    Story::new(model.build().unwrap())
        .scenario()
        .when(BookTwo { org: "acme".into() })
        .then(&Booking::at("b-1"), [booked.clone()])
        .then(&Booking::at("b-2"), [booked])
        .then(
            &acme,
            [
                FeedEvent::Noted {
                    booking: "two".into(),
                    route: None,
                },
                noted("b-1", "org"),
                noted("b-2", "org"),
            ],
        )
}

#[test]
fn triggers_for_one_key_run_in_order_whatever_instance_they_come_from() {
    // Two bookings on two instances for one org: keyed by the org, their
    // reactions run in turn, so the feed has them in the order they were booked.
    fanned(true).check();
    // Keyed by instance, the reactions write the feed in either order.
    let failed = fanned(false)
        .outcome()
        .expect_err("another order is explored");
    assert_eq!(
        failed.reason(),
        "Then: on Feed/acme\n  expected [Noted { booking: \"two\", route: None }, Noted { booking: \"b-1\", route: Some(\"org\") }, Noted { booking: \"b-2\", route: Some(\"org\") }]\n  actual   [Noted { booking: \"two\", route: None }, Noted { booking: \"b-2\", route: Some(\"org\") }, Noted { booking: \"b-1\", route: Some(\"org\") }]\n  The same events, in another order. 3 different commands wrote them in step 1; if the model does not order them, wrap them in any_order(...)\n  in another order of concurrent work: policy NoteBookings ← Booked (Booking/b-2#1) ran before policy NoteBookings ← Booked (Booking/b-1#1)"
    );
}
