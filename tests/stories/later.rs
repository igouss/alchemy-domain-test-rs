//! An answer that comes from another thread, a little later: what a real
//! call's adapter awaits.

use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

pub(crate) struct Later<T>(Arc<Mutex<(Option<T>, Option<Waker>)>>);

impl<T> Future for Later<T> {
    type Output = T;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        let mut slot = self.0.lock().expect("the answering thread never panics");
        if let Some(value) = slot.0.take() {
            Poll::Ready(value)
        } else {
            slot.1 = Some(cx.waker().clone());
            Poll::Pending
        }
    }
}

pub(crate) fn later<T: Send + 'static>(value: T) -> Later<T> {
    let slot = Arc::new(Mutex::new((None, None::<Waker>)));
    let theirs = slot.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(20));
        let mut slot = theirs.lock().expect("the story never panics holding it");
        slot.0 = Some(value);
        if let Some(waker) = slot.1.take() {
            waker.wake();
        }
    });
    Later(slot)
}
