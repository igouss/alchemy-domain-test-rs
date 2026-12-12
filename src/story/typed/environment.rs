//! A story's steps that set what the system runs in: the clock, the vault
//! and services; and what the story carries, which its steps that send, ask,
//! read and start take what they declare from.

use crate::aggregate::Command;
use crate::context::{CarriesFor, Computed, Context, Provided, RequestContext};
use crate::dynamic::{Advance, ClockAt, Name};
use crate::message::short_type_names;
use crate::model::Services;
use crate::story::{Carried, Computes, Sent, Step, Story, WhiteBox};
use std::marker::PhantomData;
use std::rc::Rc;
use std::time::Duration;

/// What a typed story carries, of type `X`: the value its last `provide`
/// gave it, or what its `provide_with` computes at each `when` (or why it
/// could not, naming it).
pub(crate) enum Carrying<X> {
    Value(Rc<X>),
    Computed(Computes<X>),
}

impl<X> Clone for Carrying<X> {
    fn clone(&self) -> Self {
        match self {
            Carrying::Value(value) => Carrying::Value(value.clone()),
            Carrying::Computed(make) => Carrying::Computed(make.clone()),
        }
    }
}

impl<X> Carrying<X> {
    /// What a query, a read, a peek or a saga's start of `W` takes of what
    /// the story carries: the request contexts `W` declares, `Y`. What
    /// `provide_with` computes it takes nothing of.
    pub(crate) fn read_by<Y: Context, W>(&self) -> Services
    where
        X: CarriesFor<Y, W>,
    {
        match self {
            Carrying::Value(carrier) => carrier.carried_for(),
            Carrying::Computed(_) => Services::default(),
        }
    }
}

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
    /// takes it from `carrier` (see [`Carries`](crate::context::Carries)); one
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
    /// A story that needs several request contexts provides them as one
    /// value: their tuple, or a value of its own that carries each (see
    /// [`Carrier`](crate::context::Carrier)). A step that declares none is
    /// sent with what `carrier` is of itself (see [`Provided`]).
    pub fn provide<T: Provided>(self, carrier: T) -> Story<R, L, T> {
        let carrier = Rc::new(carrier);
        let shown = format!("{carrier:?}");
        let contexts = carrier.clone().contexts(Services::default());
        let carry = Step::Carry { carrier: carrier_name::<T>(), contexts, shown: Some(shown) };
        Story {
            steps: self.steps.step(carry),
            carried: Carrying::Value(carrier),
            reach: PhantomData,
        }
    }

    /// Provide a request context computed for each command, as a middleware
    /// computes it for each request, from the command and the instances it
    /// is for: from here on, the story carries it at each `when` ([`Computed`]),
    /// instead of what it carried before. If `make` fails, the `when` fails,
    /// naming it. A query or a read does not run it, as upstream's does not:
    /// one of what declares `T` does not compile after it, nor does a
    /// `start` of a saga that declares it.
    ///
    /// ```compile_fail,E0277
    /// # use alchemy_domain_test::prelude::*;
    /// # use bank_domain::*;
    /// #[story]
    /// fn main() {
    ///     Story::new()
    ///         .provide_with(|_| Ok(CurrentActor::Customer("sam")))
    ///         .read_none(AccountSummary, "a-1");
    /// }
    /// ```
    ///
    /// ```compile_fail,E0277
    /// # use alchemy_domain_test::prelude::*;
    /// # use bank_domain::CurrentActor;
    /// /// Settles what an actor asks to settle.
    /// #[derive(Debug, Saga)]
    /// #[saga(context = CurrentActor)]
    /// struct Settle;
    ///
    /// #[story]
    /// fn main() {
    ///     let _ = Story::new()
    ///         .provide_with(|_| Ok(CurrentActor::Customer("sam")))
    ///         .start(Settle, "s-1", ());
    /// }
    /// ```
    pub fn provide_with<T: RequestContext>(
        self,
        make: impl Fn(&Sent<'_>) -> Result<T, String> + 'static,
    ) -> Story<WhiteBox, L, Computed<T>> {
        let carrier = carrier_name::<T>();
        let carry =
            Step::Carry { carrier: carrier.clone(), contexts: Services::default(), shown: None };
        let make = Rc::new(move |sent: &Sent<'_>| {
            make(sent)
                .map(Computed)
                .map_err(|error| format!("{carrier} could not be provided: {error}"))
        });
        Story {
            steps: self.steps.step(carry),
            carried: Carrying::Computed(make),
            reach: PhantomData,
        }
    }

    /// What a `when` of `C` takes of what the story carries: the request
    /// contexts `C` declares, or how to compute them at the `when`.
    pub(in crate::story) fn carried_by<C: Command>(&self) -> Carried
    where
        X: CarriesFor<C::Context, C>,
    {
        match &self.carried {
            Carrying::Value(carrier) => Carried::Value(carrier.carried_for()),
            Carrying::Computed(make) => {
                let make = make.clone();
                Carried::Computed(Rc::new(move |sent| {
                    Ok(CarriesFor::<C::Context, C>::carried_for(&make(sent)?))
                }))
            }
        }
    }
}

/// How a story's step names what it carries: `CurrentActor`, `(Operator, Desk)`.
fn carrier_name<T>() -> Name {
    Name::from(short_type_names::<T>())
}
