//! Request contexts: what a command or a query is sent with besides itself,
//! such as who sends it (upstream's `Domain.RequestContext`, which a
//! command's or a query's middleware `provides`). A command declares the
//! contexts it is sent with as its [`Context`](crate::aggregate::Command::Context),
//! and its `decide` reads them with [`Cx::context`](crate::aggregate::Cx::context):
//! a declared one is always there, and one not declared cannot be read. A
//! command sent without one it declares dies before it is decided.
//!
//! A [`Story`](crate::story::Story) says in its type what it carries: what
//! its last `provide` gave it, a [`Provided`] value. A step that sends, asks,
//! reads or starts what declares a context compiles only after a `provide` of a
//! value that [`Carries`] it, as upstream's type checker refuses a story that
//! does not provide it, and the step takes the context from that value
//! through that same impl.

use crate::aggregate::Command;
use crate::dynamic::{Name, ServiceKey};
use crate::message::{Defect, short_type_name};
use crate::model::Services;
use crate::symbolic::Symbolic;
use std::fmt;
use std::rc::Rc;

/// A type a request carries as its context, such as the current actor
/// (upstream's `Domain.RequestContext`): `impl RequestContext for CurrentActor {}`.
/// A story, a host's caller and `Verify` provide it; a policy or a saga
/// provides it to the commands it sends and the sagas it starts. It is a value, cloned into each
/// request that is sent with it.
pub trait RequestContext: Clone + fmt::Debug + 'static {}

/// What a story provides, and carries from then on (see [`Story::provide`](crate::story::Story::provide)):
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
pub trait Provided: sealed::Provided + fmt::Debug + 'static {
    /// `services`, with what it provides of itself to a step that declares
    /// no request context: a request context itself, each of a tuple's, and
    /// a [`Carrier`] of several under its own type, which no command declares.
    fn contexts(self: Rc<Self>, services: Services) -> Services;
}

/// Only this crate's impls make a [`Provided`]: a value's contexts are never written by hand.
mod sealed {
    pub trait Provided {}
}

impl<S: Carrier> sealed::Provided for S {}

impl<S: Carrier> Provided for S {
    fn contexts(self: Rc<Self>, services: Services) -> Services {
        services.with_shared(self)
    }
}

/// A value of the application's that carries several request contexts, as
/// an `axum` state carries its parts: `impl Carrier for It {}`, and for each
/// part `impl Carries<Part> for It`, which hands it over. It then carries
/// every tuple of its parts too. Every [`RequestContext`] is one, and
/// carries itself.
///
/// ```
/// # use alchemy_domain_test::prelude::*;
/// # use alchemy_domain_test::context::{Carrier, Carries};
/// # use bank_domain::CurrentActor;
/// #[derive(Clone, Debug)]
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
pub trait Carrier: fmt::Debug + 'static {}

impl<T: RequestContext> Carrier for T {}

/// What a story carries before its first `provide`: nothing, which every
/// step that declares no request context takes.
impl Carrier for () {}

/// A story that carries `Self` (what its last `provide` gave it) sends,
/// asks and reads what declares `X`, and each such step takes `X` from it
/// with [`carried`](Self::carried): every story what declares `()`, a
/// [`RequestContext`] or a tuple of them what declares it, and a
/// [`Carrier`] of several what declares each one it carries, and each tuple
/// of those.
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

/// What a story's step that sends, asks, reads or starts `W` needs: that
/// the story carries `X`, what `W` declares. Every story that [`Carries`]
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

impl<S: Carries<X>, X: Context, W> CarriesFor<X, W> for S {
    fn carried_for(&self) -> Services {
        self.carried().provide(Services::default())
    }
}

/// What a story whose [`provide_with`](crate::story::Story::provide_with)
/// computes a `T` carries at a `when`: the one computed for its command. It
/// carries `T` for a command alone: a query or a read does not run what
/// `provide_with` computes, as upstream's does not.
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

/// The request contexts a command or a query declares: `()` for none, one
/// [`RequestContext`], or a tuple of up to four. What its middleware
/// `provides`, in upstream's terms.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a list of request contexts",
    note = "a context is `()`, one type that implements `RequestContext`, or a tuple of up to four of them"
)]
pub trait Context: 'static {
    /// How a handler reads them: `()`, `&T`, or a tuple of references.
    type Ref<'a>: Copy;

    /// Each one, in the order declared.
    fn declared() -> Vec<ContextKey>;

    /// Each one, read from the services provided; or the first that is not.
    ///
    /// # Errors
    /// The first request context the services lack.
    fn read(services: &Services) -> Result<Self::Ref<'_>, ContextKey>;

    /// `services`, with each one provided.
    fn provide(&self, services: Services) -> Services;

    /// Each one, as a handler reads it.
    fn refs(&self) -> Self::Ref<'_>;
}

/// A request context a command or a query declares: the key it is provided
/// under, and its name as a failure shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextKey {
    /// The key the request context is provided under among the services.
    pub key: ServiceKey,
    /// Its name as a failure shows it: `CurrentActor`.
    pub name: Name,
}

impl ContextKey {
    /// The request context of type `T`, named after the type: `CurrentActor`.
    #[must_use]
    pub fn of<T: 'static>() -> ContextKey {
        ContextKey { key: ServiceKey::of::<T>(), name: Name::of_static(short_type_name::<T>()) }
    }

    /// The request context a model defined at run time provides by its name.
    #[must_use]
    pub fn named(name: impl Into<Name>) -> ContextKey {
        let name = name.into();
        ContextKey { key: ServiceKey::Named(name.clone()), name }
    }
}

/// The first of `declared` that `services` lack.
pub(crate) fn unprovided<'k>(
    declared: &'k [ContextKey],
    services: &Services,
) -> Option<&'k ContextKey> {
    declared.iter().find(|context| services.service(&context.key).is_none())
}

/// How a command `of` sent without the request context `missing` dies:
/// `Reset needs the request context Operator, and was sent without it`.
pub(crate) fn sent_without(of: &str, missing: &ContextKey) -> Defect {
    Defect::new(format!("{of} needs the request context {}, and was sent without it", missing.name))
}

/// How a query `of` asked without the request context `missing` dies.
pub(crate) fn asked_without(of: &str, missing: &ContextKey) -> Defect {
    Defect::new(format!(
        "{of} needs the request context {}, and was asked without it",
        missing.name
    ))
}

/// How a read of the view or the stream `of` sent without the request
/// context `missing` dies.
pub(crate) fn read_without(of: &str, missing: &ContextKey) -> Defect {
    Defect::new(format!("{of} needs the request context {}, and was read without it", missing.name))
}

/// How a run of the saga `of` started without the request context
/// `missing` dies.
pub(crate) fn started_without(of: &str, missing: &ContextKey) -> Defect {
    Defect::new(format!(
        "{of} needs the request context {}, and was started without it",
        missing.name
    ))
}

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

        impl<$($t: RequestContext),+> sealed::Provided for ($($t,)+) {}

        impl<$($t: RequestContext),+> Provided for ($($t,)+) {
            fn contexts(self: Rc<Self>, services: Services) -> Services {
                Context::provide(&*self, services)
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

        impl<$($t: RequestContext + Symbolic),+> SymbolicContext for ($($t,)+) {
            fn each<V: EachSymbolicContext>(visitor: &mut V) {
                $(visitor.context::<$t>();)+
            }

            fn fresh(make: &mut impl MakeContext) -> Self {
                ($(make.make::<$t>(),)+)
            }
        }
    };
}

tuple_context!((A, a), (B, b));
tuple_context!((A, a), (B, b), (C, c));
tuple_context!((A, a), (B, b), (C, c), (D, d));

/// A [`Context`] whose every request context is [`Symbolic`]: what a
/// prover makes fresh for each command that declares it.
#[diagnostic::on_unimplemented(
    message = "the request contexts `{Self}` are not all `Symbolic`",
    note = "a proof sends each command with any value of each request context it declares: derive `Symbolic` for each"
)]
pub trait SymbolicContext: Context + Sized {
    /// Hand each request context to `visitor`, in the order declared.
    fn each<V: EachSymbolicContext>(visitor: &mut V);

    /// Each request context, made by `make`, in the order declared.
    fn fresh(make: &mut impl MakeContext) -> Self;
}

/// What a [`SymbolicContext`] hands each of its request contexts to.
pub trait EachSymbolicContext {
    /// Take `T`, the next request context declared, in the order declared.
    fn context<T: RequestContext + Symbolic>(&mut self);
}

/// What makes each request context of a [`SymbolicContext`] fresh.
pub trait MakeContext {
    /// A value of `T` to send a command with: a prover makes a fresh symbolic one.
    fn make<T: RequestContext + Symbolic>(&mut self) -> T;
}

impl SymbolicContext for () {
    fn each<V: EachSymbolicContext>(_: &mut V) {}

    fn fresh(_: &mut impl MakeContext) {}
}

impl<T: RequestContext + Symbolic> SymbolicContext for T {
    fn each<V: EachSymbolicContext>(visitor: &mut V) {
        visitor.context::<T>();
    }

    fn fresh(make: &mut impl MakeContext) -> T {
        make.make()
    }
}
