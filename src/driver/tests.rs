//! What a driver is sent through the erased operations a story's run takes: a value of another
//! type than a command's or a query's input.

use super::sealed::Drives;
use super::{App, AppDriver, Asks, Sends};
use crate::dynamic::{Key, Val};
use crate::host::block_on;
use crate::model::Services;
use crate::query::PageOptions;
use crate::{Defect, Exit};
use alchemy_domain_derive::{Command, Message, Query};
use std::convert::Infallible;
use std::future::{Future, ready};

#[derive(Clone, Debug, PartialEq, Message, Command)]
struct Note;

#[derive(Query)]
#[query(output = usize)]
struct Notes;

struct Notebook(usize);

impl App for Notebook {
    type Config = ();
    type Commands = (Note,);
    type Queries = (Notes,);

    fn start((): &()) -> impl Future<Output = Result<Notebook, Defect>> {
        ready(Ok(Notebook(0)))
    }
}

impl Sends<Note> for Notebook {
    fn send(&mut self, Note: Note, _: &Services) -> impl Future<Output = Exit<(), Infallible>> {
        self.0 += 1;
        ready(Exit::Success(()))
    }
}

impl Asks<Notes> for Notebook {
    fn ask(
        &mut self,
        (): (),
        _: &PageOptions,
        _: &Services,
    ) -> impl Future<Output = Exit<usize, Infallible>> {
        ready(Exit::Success(self.0))
    }
}

#[test]
fn a_value_of_another_type_dies() {
    let app = AppDriver::<Notebook>::default();
    let services = Services::default();
    let mut session = block_on(app.start()).expect("a session");
    let sent =
        block_on(app.send(&mut session, &Key::command::<Note>(), &Val::new(5_i64), &services));
    assert_eq!(sent, Exit::Die(Defect::new("Note was sent a i64")));
    let asked = block_on(app.query(
        &mut session,
        &Key::query::<Notes>(),
        &Val::new(5_i64),
        &PageOptions::new(),
        &services,
    ));
    assert_eq!(asked, Exit::Die(Defect::new("Notes was asked with another input type")));
}

#[test]
fn app_stop_runs_after_story_and_verify_traces() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct TrackedApp {
        stops: Arc<AtomicUsize>,
    }

    impl App for TrackedApp {
        type Config = Arc<AtomicUsize>;
        type Commands = (Note,);
        type Queries = ();

        fn start(
            stops: &Arc<AtomicUsize>,
        ) -> impl std::future::Future<Output = Result<Self, Defect>> {
            std::future::ready(Ok(Self { stops: Arc::clone(stops) }))
        }

        fn stop(self) -> impl std::future::Future<Output = ()> {
            self.stops.fetch_add(1, Ordering::Relaxed);
            std::future::ready(())
        }
    }

    impl Sends<Note> for TrackedApp {
        fn send(
            &mut self,
            _: Note,
            _: &Services,
        ) -> impl std::future::Future<Output = Exit<(), Infallible>> {
            std::future::ready(Exit::Success(()))
        }
    }

    let stops = Arc::new(AtomicUsize::new(0));
    let driver = AppDriver::<TrackedApp>::new(Arc::clone(&stops));

    crate::Story::new().when(Note).replied(()).check_on(&driver);
    assert_eq!(stops.load(Ordering::Relaxed), 1, "passing story calls stop");

    let err = crate::Story::new()
        .clock("2026-01-01T00:00:00Z")
        .outcome_on(&driver)
        .expect_err("TrackedApp does not control its clock");
    assert_ne!(err.reason(), "");
    assert_eq!(stops.load(Ordering::Relaxed), 2, "failing story still calls stop");

    crate::Verify::driver(&driver).check_trace([crate::act(Note)]);
    assert_eq!(stops.load(Ordering::Relaxed), 3, "verify trace calls stop");
}
