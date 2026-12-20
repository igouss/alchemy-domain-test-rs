//! Effects a policy or saga waits on at once, as upstream's `Effect.all`,
//! `Effect.forEach(.., { concurrency })` and `raceAll` do.
//!
//! They work with any futures, and with the runtime's in particular: every
//! branch is polled in the order given, each time the task is, so two stubbed
//! calls made at once are both pending, in that order, for the story to
//! answer in any order. What the branches wait on merges: the task wakes for
//! the first of their answers, deadlines or real calls, and a branch that dies
//! kills the whole task, as a defect in one of upstream's fibers does.

use std::future::{Future, poll_fn};
use std::pin::Pin;
use std::task::{Context, Poll};

enum Branch<F: Future> {
    Running(Pin<Box<F>>),
    Done(F::Output),
}

enum MaybeDone<F: Future> {
    Running(Pin<Box<F>>),
    Done(F::Output),
    Taken,
}

impl<F: Future> MaybeDone<F> {
    fn poll(&mut self, context: &mut Context<'_>) -> bool {
        let MaybeDone::Running(future) = self else {
            return true;
        };
        match future.as_mut().poll(context) {
            Poll::Ready(value) => {
                *self = MaybeDone::Done(value);
                true
            }
            Poll::Pending => false,
        }
    }

    fn take(&mut self) -> Option<F::Output> {
        match std::mem::replace(self, MaybeDone::Taken) {
            MaybeDone::Done(value) => Some(value),
            other => {
                *self = other;
                None
            }
        }
    }
}

/// Wait for every future, polled together: their outputs, in the order given.
/// In a policy's `react` or a saga, `all(parties.iter().map(|id| cx.call(..)))`
/// makes every call at once. See [the module's example](crate::effects#examples).
pub async fn all<F: Future>(futures: impl IntoIterator<Item = F>) -> Vec<F::Output> {
    let mut branches: Vec<Branch<F>> =
        futures.into_iter().map(|f| Branch::Running(Box::pin(f))).collect();
    poll_fn(|context| {
        let mut done = true;
        for branch in &mut branches {
            if let Branch::Running(future) = branch {
                match future.as_mut().poll(context) {
                    Poll::Ready(value) => *branch = Branch::Done(value),
                    Poll::Pending => done = false,
                }
            }
        }
        if done {
            Poll::Ready(
                branches
                    .drain(..)
                    .filter_map(|branch| match branch {
                        Branch::Done(value) => Some(value),
                        Branch::Running(_) => None,
                    })
                    .collect(),
            )
        } else {
            Poll::Pending
        }
    })
    .await
}

/// Wait for two futures of different types, polled together. See [the
/// module's example](crate::effects#examples).
pub async fn join<A: Future, B: Future>(a: A, b: B) -> (A::Output, B::Output) {
    let mut a = MaybeDone::Running(Box::pin(a));
    let mut b = MaybeDone::Running(Box::pin(b));
    poll_fn(|context| {
        let a_done = a.poll(context);
        let b_done = b.poll(context);
        if a_done
            && b_done
            && let (Some(first), Some(second)) = (a.take(), b.take())
        {
            return Poll::Ready((first, second));
        }
        Poll::Pending
    })
    .await
}

/// Wait for the first future to end, polled together; the others are dropped.
/// When several end in one poll, the first in the order given wins. A stubbed
/// call a dropped branch was waiting on is withdrawn: no step answers it.
/// See [the module's example](crate::effects#examples).
///
/// # Panics
/// When given no future: a race nobody runs never ends.
pub async fn race<F: Future>(futures: impl IntoIterator<Item = F>) -> F::Output {
    let mut running: Vec<Pin<Box<F>>> = futures.into_iter().map(Box::pin).collect();
    assert!(!running.is_empty(), "a race needs at least one future");
    poll_fn(|context| {
        for future in &mut running {
            if let Poll::Ready(value) = future.as_mut().poll(context) {
                return Poll::Ready(value);
            }
        }
        Poll::Pending
    })
    .await
}
