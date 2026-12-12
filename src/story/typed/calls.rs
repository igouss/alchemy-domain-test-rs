//! A story's steps about calls to external operations: `call`, the
//! answers of a stubbed one, and how a real one ended.

use crate::dynamic::Val;
use crate::message::{Defect, Exit};
use crate::saga::Operation;
use crate::story::{Ending, Op, Story, WhiteBox};
use std::rc::Rc;

impl<R, L> Story<R, L> {
    fn expect_call<O: Operation>(
        self,
        tag: Option<&str>,
        matches: impl Fn(&O) -> bool + 'static,
    ) -> Story<WhiteBox, L> {
        let matches = Rc::new(move |args: &Val| args.downcast_ref::<O>().is_some_and(&matches));
        self.then_do(|steps| steps.call_on(Op::of::<O>(tag), matches, None))
    }

    /// A call to an external operation was made, with arguments that pass
    /// `matches`. Every call needs one: a stubbed call before it is answered,
    /// a real call before it is asserted. Each call is matched once, earliest first.
    pub fn call<O: Operation>(self, matches: impl Fn(&O) -> bool + 'static) -> Story<WhiteBox, L> {
        self.expect_call(None, matches)
    }

    /// A call to an external operation was made with these arguments: like
    /// [`call`](Self::call) with `|op| *op == args`, and written back as this code, as the story
    /// `Verify` prints writes a call (upstream's `Story.call(op, args)`, with every argument).
    pub fn call_with<O: Operation>(self, args: O) -> Story<WhiteBox, L> {
        let expected = Val::new(args);
        let written = Some(expected.clone());
        let matches = Rc::new(move |args: &Val| *args == expected);
        self.then_do(|steps| steps.call_on(Op::of::<O>(None), matches, written))
    }

    /// Like [`call`](Self::call), naming the call so a later step can answer or assert exactly it.
    pub fn call_as<O: Operation>(
        self,
        tag: &str,
        matches: impl Fn(&O) -> bool + 'static,
    ) -> Story<WhiteBox, L> {
        self.expect_call(Some(tag), matches)
    }

    fn answer<O: Operation>(self, tag: Option<&str>, answer: Exit<Val, Val>) -> Story<WhiteBox, L> {
        self.then_do(|steps| steps.answer_on(Op::of::<O>(tag), answer))
    }

    /// Answer the only waiting call to a stubbed operation.
    pub fn succeed<O: Operation>(self, value: O::Output) -> Story<WhiteBox, L> {
        self.answer::<O>(None, Exit::Success(Val::new(value)))
    }

    /// Answer the call a `call_as` step named.
    pub fn succeed_as<O: Operation>(self, tag: &str, value: O::Output) -> Story<WhiteBox, L> {
        self.answer::<O>(Some(tag), Exit::Success(Val::new(value)))
    }

    /// Fail a waiting call with the operation's declared error, as when the vendor refuses.
    pub fn fail<O: Operation>(self, error: O::Error) -> Story<WhiteBox, L> {
        self.answer::<O>(None, Exit::Failure(Val::new(error)))
    }

    /// Like [`fail`](Self::fail), for the call a `call_as` step named.
    pub fn fail_as<O: Operation>(self, tag: &str, error: O::Error) -> Story<WhiteBox, L> {
        self.answer::<O>(Some(tag), Exit::Failure(Val::new(error)))
    }

    /// Fail a waiting call with a defect, as when the transport breaks: the
    /// policy or saga run that made it dies.
    pub fn die<O: Operation>(self, defect: &str) -> Story<WhiteBox, L> {
        self.answer::<O>(None, Exit::Die(Defect::new(defect)))
    }

    /// Like [`die`](Self::die), for the call a `call_as` step named.
    pub fn die_as<O: Operation>(self, tag: &str, defect: &str) -> Story<WhiteBox, L> {
        self.answer::<O>(Some(tag), Exit::Die(Defect::new(defect)))
    }

    fn ended<O: Operation>(self, tag: Option<&str>, expected: Ending) -> Story<WhiteBox, L> {
        self.then_do(|steps| steps.ended_on(Op::of::<O>(tag), expected))
    }

    /// A real call to an operation that is not stubbed returned this value.
    pub fn returned<O: Operation>(self, value: O::Output) -> Story<WhiteBox, L> {
        self.ended::<O>(None, Ending::Returned(Val::new(value)))
    }

    /// Like [`returned`](Self::returned), for the call a `call_as` step named.
    pub fn returned_as<O: Operation>(self, tag: &str, value: O::Output) -> Story<WhiteBox, L> {
        self.ended::<O>(Some(tag), Ending::Returned(Val::new(value)))
    }

    /// A real call to an operation that is not stubbed failed with this error.
    pub fn failed<O: Operation>(self, error: O::Error) -> Story<WhiteBox, L> {
        self.ended::<O>(None, Ending::Failed(Val::new(error)))
    }

    /// Like [`failed`](Self::failed), for the call a `call_as` step named.
    pub fn failed_as<O: Operation>(self, tag: &str, error: O::Error) -> Story<WhiteBox, L> {
        self.ended::<O>(Some(tag), Ending::Failed(Val::new(error)))
    }

    /// A real call to an operation that is not stubbed died, with any defect
    /// (see [`InMemory::adapter_exit`](crate::driver::InMemory::adapter_exit)). The policy or
    /// saga run that made it died too, and fails the story unless it is asserted.
    pub fn died<O: Operation>(self) -> Story<WhiteBox, L> {
        self.ended::<O>(None, Ending::Died)
    }

    /// Like [`died`](Self::died), for the call a `call_as` step named.
    pub fn died_as<O: Operation>(self, tag: &str) -> Story<WhiteBox, L> {
        self.ended::<O>(Some(tag), Ending::Died)
    }
}
