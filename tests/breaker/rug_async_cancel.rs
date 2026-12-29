//! Rug #1: Async cancellation, mid-`.await` future drop, waker deduplication, and panic unwind.

use alchemy_domain_test::host::{Host, block_on};
use alchemy_domain_test::saga::{Executes, Operation, Saga};
use alchemy_domain_test::{Defect, Effects, Model};
use std::cell::Cell;
use std::convert::Infallible;
use std::future::Future;
use std::pin::pin;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Context, Poll, Wake, Waker};

#[derive(Clone, Debug, PartialEq, alchemy_domain_test::Message)]
struct SlowOp;
impl Operation for SlowOp {
    const SYSTEM: &'static str = "SlowSys";
    const NAME: &'static str = "hang";
    type Output = ();
    type Error = Infallible;
}

#[derive(Debug, Saga)]
#[saga(output = i64)]
struct FastSaga;
impl Executes<FastSaga> for FastSaga {
    fn run(&self, _: Effects, _: String, (): ()) -> impl Future<Output = Result<i64, Infallible>> {
        std::future::ready(Ok(7))
    }
}

#[derive(Debug, Saga)]
struct SlowSaga;
impl Executes<SlowSaga> for SlowSaga {
    async fn run(&self, fx: Effects, _: String, (): ()) -> Result<(), Infallible> {
        let _ = fx.call(SlowOp).await;
        Ok(())
    }
}

#[derive(Debug, Saga)]
struct PanicSaga;
impl Executes<PanicSaga> for PanicSaga {
    fn run(&self, _: Effects, _: String, (): ()) -> impl Future<Output = Result<(), Infallible>> {
        std::future::poll_fn(|_| panic!("mid-poll saga boom"))
    }
}

struct CountWaker(AtomicUsize);
impl Wake for CountWaker {
    fn wake(self: Arc<Self>) {
        self.0.fetch_add(1, Ordering::Relaxed);
    }
}

#[test]
fn settle_dropped_mid_flight_still_wakes_completed_saga_waiters() {
    let model = Model::builder("CancelWakeM")
        .saga(FastSaga, |_| FastSaga)
        .saga(SlowSaga, |_| SlowSaga)
        .build()
        .unwrap();
    let host =
        Host::builder(model).adapter::<SlowOp, _, _>(|_| std::future::pending()).build().unwrap();

    host.start(FastSaga, "fast", ()).unwrap();
    host.start(SlowSaga, "slow", ()).unwrap();

    let result_waker_count = Arc::new(CountWaker(AtomicUsize::new(0)));
    let result_waker = Waker::from(result_waker_count.clone());
    let mut res_cx = Context::from_waker(&result_waker);

    let mut result_fut = pin!(host.result(FastSaga, "fast"));
    assert!(matches!(result_fut.as_mut().poll(&mut res_cx), Poll::Pending));

    {
        let settle_waker = Waker::from(Arc::new(CountWaker(AtomicUsize::new(0))));
        let mut settle_cx = Context::from_waker(&settle_waker);
        let mut settle_fut = pin!(host.settle());
        assert!(matches!(settle_fut.as_mut().poll(&mut settle_cx), Poll::Pending));
    }

    assert!(result_waker_count.0.load(Ordering::Relaxed) >= 1);
    assert!(matches!(result_fut.as_mut().poll(&mut res_cx), Poll::Ready(Ok(7))));
}

#[test]
fn polling_host_result_repeatedly_deduplicates_wakers_and_survives_drop() {
    let model = Model::builder("DedupWakeM").saga(FastSaga, |_| FastSaga).build().unwrap();
    let host = Host::builder(model).build().unwrap();
    host.start(FastSaga, "f", ()).unwrap();

    let same_count = Arc::new(CountWaker(AtomicUsize::new(0)));
    let same_waker = Waker::from(same_count.clone()).clone();
    let mut same_cx = Context::from_waker(&same_waker);
    let mut result_fut = pin!(host.result(FastSaga, "f"));
    for _ in 0..500 {
        assert!(matches!(result_fut.as_mut().poll(&mut same_cx), Poll::Pending));
    }

    block_on(host.settle()).unwrap();
    assert_eq!(same_count.0.load(Ordering::Relaxed), 1);
    assert_eq!(block_on(host.result(FastSaga, "f")).unwrap(), 7);
}

#[test]
fn panic_mid_settle_clears_driving_and_active_poll_guards() {
    let hits = Rc::new(Cell::new(0usize));
    let model = Model::builder("PanicGuardM")
        .saga(PanicSaga, |_| PanicSaga)
        .saga(FastSaga, |_| FastSaga)
        .build()
        .unwrap();
    let host = Host::builder(model).build().unwrap();
    host.start(PanicSaga, "boom", ()).unwrap();
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = block_on(host.settle());
    }));
    assert!(caught.is_err());

    host.start(FastSaga, "ok", ()).unwrap();
    block_on(host.settle()).unwrap();
    assert_eq!(block_on(host.result(FastSaga, "ok")).unwrap(), 7);
    assert_eq!(hits.get(), 0);
    let _ = Defect::new("unused-marker");
}
