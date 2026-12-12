//! A story's steps that set what the system runs in: the clock, the vault
//! and services.

use crate::context::{Carrier, RequestContext};
use crate::dynamic::{Advance, ClockAt, Name, ServiceKey};
use crate::message::short_type_name;
use crate::model::Services;
use crate::story::{Carried, DynStory, Provider, Sent, Step, Story, WhiteBox};
use std::any::Any;
use std::rc::Rc;
use std::time::Duration;

impl<R, L, X> Story<R, L, X> {
    /// Move the clock to a time, a [`Timestamp`](crate::time::Timestamp) or
    /// its RFC 3339 text (`"2026-01-02T09:00:00Z"`, or a date): later
    /// commands are stamped with it, and scheduled commands and saga sleeps
    /// that are now due fire. It only moves forward: a time before the
    /// clock's fails the step, as do text that is not a time and a driver
    /// that does not control its clock.
    pub fn clock(self, at: impl Into<ClockAt>) -> Story<R, L, X> {
        self.then_do(|steps| steps.clock(at))
    }

    /// Move the clock forward by a duration, and let what falls due by then
    /// run. A driver that does not control its clock fails the step.
    pub fn advance(self, by: Duration) -> Story<R, L, X> {
        self.then_do(|steps| steps.advance(Advance::By(by)))
    }

    /// Shred a subject's key in the story's vault (upstream's `Story.shred`):
    /// nothing sealed for them opens afterwards, and every stored event and
    /// state stays as it was.
    pub fn shred(self, subject: impl Into<String>) -> Story<WhiteBox, L, X> {
        self.then_do(|steps| steps.shred(subject))
    }

    /// Provide a request context to every command, query and read after it,
    /// as their middleware would (who is sending, say): from here on, the
    /// story carries `carrier`, instead of what it carried before, and its
    /// type says so. A step that sends, asks or reads what declares a context
    /// the story does not carry does not compile, as upstream's type checker
    /// refuses it:
    ///
    /// ```compile_fail,E0277
    /// # use alchemy_domain_test::prelude::*;
    /// # use bank_domain::*;
    /// #[story]
    /// fn main() {
    ///     Story::new().when(DepositMoney { account_id: "a-1", amount: 100 });
    ///     // error[E0277]: `DepositMoney` needs `.provide(CurrentActor)` before it
    /// }
    /// ```
    ///
    /// A query and a read of a view or a stream that guards its reads are refused the same way:
    ///
    /// ```compile_fail,E0277
    /// # use alchemy_domain_test::prelude::*;
    /// # use alchemy_domain_test::query::PageOptions;
    /// # use bank_domain::*;
    /// #[story]
    /// fn main() {
    ///     Story::new().query_rows(AccountMovements, ForAccount { account: "a-1" }, PageOptions::new(), [] as [LedgerRow; 0]);
    /// }
    /// ```
    ///
    /// ```compile_fail,E0277
    /// # use alchemy_domain_test::prelude::*;
    /// # use bank_domain::*;
    /// #[story]
    /// fn main() {
    ///     Story::new().read_none(AccountSummary, "a-1");
    /// }
    /// ```
    ///
    /// A story that needs several request contexts provides one value that
    /// carries them all (see [`Carrier`]).
    pub fn provide<T: Carrier>(self, carrier: T) -> Story<R, L, T> {
        let carrier = Rc::new(carrier);
        let contexts = carrier.clone().provide(Services::default());
        self.then_do(|steps| steps.carry::<T>(Carried::Value { contexts, shown: carrier }))
    }

    /// Provide a request context computed for each command, as a middleware
    /// computes it for each request, from the command and the instances it
    /// is for: from here on, the story carries it, instead of what it carried
    /// before. If `make` fails, the `when` fails, naming it.
    pub fn provide_with<T: RequestContext>(
        self,
        make: impl Fn(&Sent<'_>) -> Result<T, String> + 'static,
    ) -> Story<WhiteBox, L, T> {
        let make: Provider =
            Rc::new(move |sent| make(sent).map(|value| Rc::new(value) as Rc<dyn Any>));
        self.then_do(|steps| {
            steps.carry::<T>(Carried::Computed { key: ServiceKey::of::<T>(), make })
        })
    }
}

impl DynStory {
    /// The step after which a typed story carries `carried`, a `T`'s.
    fn carry<T>(self, carried: Carried) -> DynStory {
        self.step(Step::Carry { carrier: Name::of_static(short_type_name::<T>()), carried })
    }
}
