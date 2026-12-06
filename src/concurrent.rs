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
use std::task::Poll;

/// Wait for every future, polled together: their outputs, in the order given.
///
/// ```
/// # use alchemy_domain_test::effects::all;
/// # use alchemy_domain_test::prelude::*;
/// # use bank_domain::{Score, Scored, ScoringUnavailable};
/// // In a policy's `react` or a saga: score every party of a transfer at once.
/// async fn score_all(
///     cx: &Effects,
///     parties: &[Str],
///     amount: Int,
/// ) -> Vec<Result<Scored, ScoringUnavailable>> {
///     all(parties.iter().map(|id| cx.call(Score { account_id: id.clone(), amount }))).await
/// }
/// ```
pub async fn all<F: Future>(futures: impl IntoIterator<Item = F>) -> Vec<F::Output> {
    let mut running: Vec<Option<Pin<Box<F>>>> =
        futures.into_iter().map(|f| Some(Box::pin(f))).collect();
    let mut outputs: Vec<Option<F::Output>> = running.iter().map(|_| None).collect();
    poll_fn(|context| {
        let mut done = true;
        for (branch, output) in running.iter_mut().zip(&mut outputs) {
            if let Some(future) = branch {
                match future.as_mut().poll(context) {
                    Poll::Ready(value) => {
                        *output = Some(value);
                        *branch = None;
                    }
                    Poll::Pending => done = false,
                }
            }
        }
        if done {
            Poll::Ready(outputs.drain(..).flatten().collect())
        } else {
            Poll::Pending
        }
    })
    .await
}

/// Wait for two futures of different types, polled together.
pub async fn join<A: Future, B: Future>(a: A, b: B) -> (A::Output, B::Output) {
    let (mut a, mut b) = (Box::pin(a), Box::pin(b));
    let (mut first, mut second) = (None, None);
    poll_fn(|context| {
        if first.is_none()
            && let Poll::Ready(value) = a.as_mut().poll(context)
        {
            first = Some(value);
        }
        if second.is_none()
            && let Poll::Ready(value) = b.as_mut().poll(context)
        {
            second = Some(value);
        }
        match (first.take(), second.take()) {
            (Some(a), Some(b)) => Poll::Ready((a, b)),
            (a, b) => {
                (first, second) = (a, b);
                Poll::Pending
            }
        }
    })
    .await
}

/// Wait for the first future to end, polled together; the others are dropped.
/// When several end in one poll, the first in the order given wins. A stubbed
/// call a dropped branch was waiting on is withdrawn: no step answers it.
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
