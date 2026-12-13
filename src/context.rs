//! Request contexts: what a command or a query is sent with besides itself,
//! such as who sends it (upstream's `Domain.RequestContext`, which a
//! command's or a query's middleware `provides`). A command declares the
//! contexts it is sent with as its [`Context`](crate::Command::Context),
//! and its `decide` reads them with [`Cx::context`](crate::Cx::context):
//! a declared one is always there, and one not declared cannot be read. A
//! command sent without one it declares dies before it is decided.
//!
//! A [`Story`](crate::Story) says in its type what it carries: what
//! its last `provide` gave it. A step that sends, asks
//! or reads what declares a context compiles only after a `provide` of a
//! value that [`Carries`] it, as upstream's type checker refuses a story that
//! does not provide it, and the step takes the context from that value
//! through that same impl.
//!
//! # Examples
//!
//! An account only a teller closes: the command declares who sends it, its
//! `decide` reads it, and a story provides it.
//!
//! ```
//! use alchemy_domain_test::prelude::*;
//! use alchemy_domain_test::context::Computed;
//! use alchemy_domain_test::story::{Sent, WhiteBox};
//!
//! #[derive(Clone, Debug, PartialEq, Message)]
//! enum Actor { Customer(String), Teller }
//! impl RequestContext for Actor {}
//!
//! #[derive(Clone, Debug, PartialEq, Message, Command)]
//! #[command(context = Actor, rejection = TellersOnly)]
//! struct Close { account: String }
//!
//! #[derive(Clone, Debug, PartialEq, Message)]
//! struct TellersOnly;
//!
//! #[derive(Clone, Debug, PartialEq, Message)]
//! enum AccountEvent { Closed }
//!
//! #[derive(Debug, Block)]
//! struct Account;
//!
//! impl Aggregate for Account {
//!     type State = ();
//!     type Event = AccountEvent;
//!     type Commands = Close;
//!     fn evolve((): (), _: &AccountEvent, _: &Envelope<'_>) {}
//! }
//!
//! impl Handles<Close> for Account {
//!     fn target(close: &Close) -> String { close.account.clone() }
//!     fn decide((): &(), _: &Close, cx: &Cx<'_, Actor>) -> Result<Vec<AccountEvent>, TellersOnly> {
//!         match cx.context() {
//!             Actor::Teller => Ok(vec![AccountEvent::Closed]),
//!             Actor::Customer(_) => Err(TellersOnly),
//!         }
//!     }
//! }
//!
//! #[story]
//! fn main() -> Result<(), DefinitionError> {
//!     Story::new()
//!         .provide(Actor::Customer("sam".into()))
//!         .when(Close { account: "a-1" })
//!         .rejected(TellersOnly)
//!         .provide(Actor::Teller)
//!         .when(Close { account: "a-1" })
//!         .then(&Account::at("a-1"), [AccountEvent::Closed])
//!         .check_on(&InMemory::new(Model::builder("Bank").aggregate(Account).build()?));
//!     // A middleware computes it from each request instead.
//!     from_the_session()
//!         .when(Close { account: "a-1" })
//!         .then(&Account::at("a-1"), [AccountEvent::Closed])
//!         .check_on(&InMemory::new(Model::builder("Bank").aggregate(Account).build()?));
//!     Ok(())
//! }
//!
//! /// Each command sent by whoever signed in to the session that sends it: a teller, on `a-1`.
//! fn from_the_session() -> Story<WhiteBox, (), Computed<Actor>> {
//!     Story::new().provide_with(|sent: &Sent<'_>| match sent.targets {
//!         [account] if account.to_string() == "Account/a-1" => Ok(Actor::Teller),
//!         _ => Err(format!("no session sends {}", sent.command).into()),
//!     })
//! }
//! ```

use crate::Command;
use crate::Defect;
use crate::block::Name;
use crate::dynamic::Key;
use crate::model::Services;
use std::fmt;
use std::rc::Rc;

pub(crate) mod request;

use bounds::CarriedBy;
pub use bounds::Context;
pub(crate) use bounds::{CarriesFor, Provided};

use crate::RequestContext;

impl<S: Carrier> Provided for S {
    fn contexts(self: Rc<Self>, services: Services) -> Services {
        services.with_shared(self)
    }
    fn shown(&self) -> String {
        fmt::from_fn(|f| self.fmt_provided(f)).to_string()
    }
}

/// A value of the application's that carries several request contexts, as
/// an `axum` state carries its parts: `impl Carrier for It {}`, and for each
/// part `impl Carries<Part> for It`, which hands it over. It then carries
/// every tuple of its parts too. Every [`RequestContext`] is one, and
/// carries itself.
///
/// # Examples
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::context::{Carrier, Carries};
/// # use bank_domain::CurrentActor;
/// #[derive(Clone, Debug, PartialEq, Message)]
/// struct Branch(&'static str);
/// impl RequestContext for Branch {}
///
/// /// Who sends, and from which branch.
/// #[derive(Debug)]
/// struct Session {
///     actor: CurrentActor,
///     branch: Branch,
/// }
///
/// impl Carrier for Session {}
/// impl Carries<CurrentActor> for Session {
///     fn carried(&self) -> CurrentActor {
///         self.actor.clone()
///     }
/// }
/// impl Carries<Branch> for Session {
///     fn carried(&self) -> Branch {
///         self.branch.clone()
///     }
/// }
/// ```
pub trait Carrier: fmt::Debug + 'static {
    /// How a story's `provide` step writes it: as its `Debug`, and a
    /// [`RequestContext`] as code ([`Message::fmt_code`](crate::Message::fmt_code)).
    ///
    /// # Errors
    /// The formatter's.
    fn fmt_provided(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

impl<T: RequestContext> Carrier for T {
    fn fmt_provided(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fmt_code(f)
    }
}

/// What a story carries before its first `provide`: nothing, which every
/// step that declares no request context takes.
impl Carrier for () {}

/// A story that carries `Self` (what its last `provide` gave it) sends,
/// asks and reads what declares `X`, and each such step takes `X` from it
/// with [`carried`](Self::carried): every story what declares `()`, a
/// [`RequestContext`] or a tuple of them what declares it, and a
/// [`Carrier`] of several what declares each one it carries, and each tuple
/// of those. See [`Carrier`'s example](crate::context::Carrier#examples).
#[diagnostic::on_unimplemented(
    message = "a story that carries `{Self}` does not carry `{X}`",
    label = "needs a story that carries `{X}`",
    note = "a story carries what its last `.provide(..)` gave it: provide a `{X}` before this step"
)]
pub trait Carries<X: Context>: Provided {
    /// Each request context `X` declares, as it carries it.
    fn carried(&self) -> X;
}

impl<S: Provided> Carries<()> for S {
    fn carried(&self) {}
}

impl<T: RequestContext> Carries<T> for T {
    fn carried(&self) -> T {
        self.clone()
    }
}

impl<S: Provided, X: CarriedBy<S>, W> CarriesFor<X, W> for S {
    fn carried_for(&self) -> Services {
        X::carried_by(self).provide(Services::default())
    }
}

impl<S: Carries<X>, X: Context> CarriedBy<S> for X {
    fn carried_by(story: &S) -> X {
        story.carried()
    }
}

/// What a story whose [`provide_with`](crate::Story::provide_with)
/// computes a `T` carries at a `when`: the one computed for its command. It
/// carries `T` for a command alone: a query or a read does not run what
/// `provide_with` computes, as upstream's does not.
/// See [the module's example](crate::context#examples).
#[derive(Debug)]
pub struct Computed<T>(pub(crate) T);

impl<T: RequestContext, C: Command<Context = T>> CarriesFor<T, C> for Computed<T> {
    fn carried_for(&self) -> Services {
        self.0.provide(Services::default())
    }
}

impl<T: RequestContext, W: 'static> CarriesFor<(), W> for Computed<T> {
    fn carried_for(&self) -> Services {
        Services::default()
    }
}

/// A request context a command or a query declares.
/// See [the module's example](crate::context#examples).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextKey {
    pub(crate) key: Key,
}

impl ContextKey {
    /// The request context of type `T`, named after the type: `CurrentActor`.
    #[must_use]
    pub fn of<T: 'static>() -> ContextKey {
        ContextKey { key: Key::service::<T>() }
    }

    /// Its name as a failure shows it: `CurrentActor`.
    pub(crate) fn name(&self) -> &Name {
        &self.key.name
    }
}

pub(crate) fn unprovided<'k>(
    declared: &'k [ContextKey],
    services: &Services,
) -> Option<&'k ContextKey> {
    declared.iter().find(|context| services.service(&context.key).is_none())
}

pub(crate) fn sent_without(of: &str, missing: &ContextKey) -> Defect {
    Defect::new(format!(
        "{of} needs the request context {}, and was sent without it",
        missing.name()
    ))
}

pub(crate) fn asked_without(of: &str, missing: &ContextKey) -> Defect {
    Defect::new(format!(
        "{of} needs the request context {}, and was asked without it",
        missing.name()
    ))
}

pub(crate) fn read_without(of: &str, missing: &ContextKey) -> Defect {
    Defect::new(format!(
        "{of} needs the request context {}, and was read without it",
        missing.name()
    ))
}

impl bounds::Sealed for () {}

impl Context for () {
    type Ref<'a> = ();

    fn declared() -> Vec<ContextKey> {
        Vec::new()
    }

    fn read(_: &Services) -> Result<(), ContextKey> {
        Ok(())
    }

    fn provide(&self, services: Services) -> Services {
        services
    }

    fn refs(&self) {}
}

impl<T: RequestContext> bounds::Sealed for T {}

impl<T: RequestContext> Context for T {
    type Ref<'a> = &'a T;

    fn declared() -> Vec<ContextKey> {
        vec![ContextKey::of::<T>()]
    }

    fn read(services: &Services) -> Result<&T, ContextKey> {
        services.get().ok_or_else(ContextKey::of::<T>)
    }

    fn provide(&self, services: Services) -> Services {
        services.with(self.clone())
    }

    fn refs(&self) -> &T {
        self
    }
}

macro_rules! tuple_context {
    ($(($t:ident, $each:ident)),+) => {
        impl<$($t: RequestContext),+> bounds::Sealed for ($($t,)+) {}

        impl<$($t: RequestContext),+> Context for ($($t,)+) {
            type Ref<'a> = ($(&'a $t,)+);

            fn declared() -> Vec<ContextKey> {
                vec![$(ContextKey::of::<$t>()),+]
            }

            fn read(services: &Services) -> Result<Self::Ref<'_>, ContextKey> {
                Ok(($(services.get::<$t>().ok_or_else(ContextKey::of::<$t>)?,)+))
            }

            fn provide(&self, services: Services) -> Services {
                let ($($each,)+) = self;
                $(let services = services.with($each.clone());)+
                services
            }

            fn refs(&self) -> Self::Ref<'_> {
                let ($($each,)+) = self;
                ($($each,)+)
            }
        }

        impl<$($t: RequestContext),+> Provided for ($($t,)+) {
            fn contexts(self: Rc<Self>, services: Services) -> Services {
                Context::provide(&*self, services)
            }
            fn shown(&self) -> String {
                crate::message::value::code(self).to_string()
            }
        }

        impl<$($t: RequestContext),+> Carries<($($t,)+)> for ($($t,)+) {
            fn carried(&self) -> Self {
                self.clone()
            }
        }

        impl<S: Carrier, $($t: RequestContext),+> Carries<($($t,)+)> for S where $(S: Carries<$t>),+ {
            fn carried(&self) -> ($($t,)+) {
                ($(Carries::<$t>::carried(self),)+)
            }
        }
    };
}

tuple_context!((A, a), (B, b));
tuple_context!((A, a), (B, b), (C, c));
tuple_context!((A, a), (B, b), (C, c), (D, d));

/// The bounds a story's steps and a command's declaration are checked by: what a story provides
/// and what a step needs it to carry, which no user names; and what a command declares, which a
/// helper over any handler's [`Cx`](crate::Cx) names.
mod bounds {
    use super::{ContextKey, Services};
    use std::fmt;
    use std::rc::Rc;

    /// What a story provides, and carries from then on (see [`Story::provide`](crate::Story::provide)):
    /// one [`RequestContext`], a tuple of up to four, which carries itself, or a
    /// [`Carrier`] of the application's that carries several. Every one is
    /// one of those: nothing else can be.
    ///
    /// ```compile_fail,E0277
    /// # use alchemy_domain_test::prelude::*;
    /// Story::new().provide(5_u32);
    /// ```
    #[diagnostic::on_unimplemented(
        message = "`{Self}` is not a request context",
        label = "a story provides a request context, a tuple of them, or a value that carries several",
        note = "implement `RequestContext` for it; a value that carries several request contexts implements `Carrier`, and `Carries` for each"
    )]
    pub trait Provided: fmt::Debug + 'static {
        /// `services`, with what it provides of itself to a step that declares
        /// no request context: a request context itself, each of a tuple's, and
        /// a [`Carrier`] of several under its own type, which no command declares.
        fn contexts(self: Rc<Self>, services: Services) -> Services;

        fn shown(&self) -> String;
    }

    /// What a story's step that sends, asks or reads `W` needs: that the
    /// story carries `X`, what `W` declares. Every story that [`Carries`]
    /// `X` has it, and one whose `provide_with` computes `X` at each `when` has
    /// it for a command (see [`Computed`]). A dynamic check's probe has it for
    /// every `X`, and asks with what the run provided (see
    /// [`AsProvided`](crate::story::AsProvided)).
    #[diagnostic::on_unimplemented(
        message = "`{W}` needs `.provide({X})` before it",
        label = "sent, asked or read by a story that does not carry `{X}`",
        note = "a story carries what its last `.provide(..)` gave it: provide a `{X}`, or a value that carries it, before this step"
    )]
    pub trait CarriesFor<X: Context, W>: 'static {
        /// Each request context `X` declares, as the story carries it for `W`, provided.
        fn carried_for(&self) -> Services;
    }

    /// The request contexts `Self` a step declares, as a story that carries `S` carries them: each
    /// one [`Carries`] gives.
    pub trait CarriedBy<S>: Context {
        /// Each request context `Self` declares, as `story` carries it.
        fn carried_by(story: &S) -> Self;
    }

    /// The request contexts a command or a query declares: `()` for none, one
    /// [`RequestContext`](crate::RequestContext), or a tuple of up to four. What its middleware
    /// `provides`, in upstream's terms. See [the module's example](crate::context#examples).
    #[diagnostic::on_unimplemented(
        message = "`{Self}` is not a list of request contexts",
        note = "a context is `()`, one type that implements `RequestContext`, or a tuple of up to four of them"
    )]
    pub trait Context: Sealed + 'static {
        /// How a handler reads them: `()`, `&T`, or a tuple of references.
        type Ref<'a>: Copy;

        /// Each one, in the order declared.
        fn declared() -> Vec<ContextKey>;

        /// Each one, read from the services provided.
        ///
        /// # Errors
        /// The first request context the services lack.
        fn read(services: &Services) -> Result<Self::Ref<'_>, ContextKey>;

        /// `services`, with each one provided.
        fn provide(&self, services: Services) -> Services;

        /// Each one, as a handler reads it.
        fn refs(&self) -> Self::Ref<'_>;
    }

    /// What [`Context`] is implemented for, and nothing else: `()`, a
    /// [`RequestContext`](crate::RequestContext), and a tuple of up to four of them.
    pub trait Sealed {}
}
