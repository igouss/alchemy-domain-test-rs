//! Request contexts: what a command or a query is sent with besides itself,
//! such as who sends it (upstream's `Domain.RequestContext`, which a
//! command's or a query's middleware `provides`). A command declares the
//! contexts it is sent with as its [`Context`](crate::aggregate::Command::Context),
//! and its `decide` reads them with [`Cx::context`](crate::aggregate::Cx::context):
//! a declared one is always there, and one not declared cannot be read. A
//! command sent without one it declares dies before it is decided.

use crate::dynamic::{Name, ServiceKey};
use crate::message::{Defect, short_type_name};
use crate::model::Services;
use crate::symbolic::Symbolic;
use std::fmt;
use std::rc::Rc;

/// A type a request carries as its context, such as the current actor
/// (upstream's `Domain.RequestContext`): `impl RequestContext for CurrentActor {}`.
/// A story, a host's caller and `Verify` provide it; a policy or a saga
/// provides it to the commands it sends.
pub trait RequestContext: fmt::Debug + 'static {}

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

impl Context for () {
    type Ref<'a> = ();

    fn declared() -> Vec<ContextKey> {
        Vec::new()
    }

    fn read(_: &Services) -> Result<(), ContextKey> {
        Ok(())
    }
}

impl<T: RequestContext> Context for T {
    type Ref<'a> = &'a T;

    fn declared() -> Vec<ContextKey> {
        vec![ContextKey::of::<T>()]
    }

    fn read(services: &Services) -> Result<&T, ContextKey> {
        services.get().ok_or_else(ContextKey::of::<T>)
    }
}

macro_rules! tuple_context {
    ($(($t:ident, $fresh:ident)),+) => {
        impl<$($t: RequestContext),+> Context for ($($t,)+) {
            type Ref<'a> = ($(&'a $t,)+);

            fn declared() -> Vec<ContextKey> {
                vec![$(ContextKey::of::<$t>()),+]
            }

            fn read(services: &Services) -> Result<Self::Ref<'_>, ContextKey> {
                Ok(($(services.get::<$t>().ok_or_else(ContextKey::of::<$t>)?,)+))
            }
        }

        impl<$($t: RequestContext + Symbolic),+> SymbolicContext for ($($t,)+) {
            type Fresh = ($(Rc<$t>,)+);

            fn each<V: EachSymbolicContext>(visitor: &mut V) {
                $(visitor.context::<$t>();)+
            }

            fn fresh(make: &mut impl MakeContext) -> Self::Fresh {
                ($(Rc::new(make.make::<$t>()),)+)
            }

            fn provide(fresh: &Self::Fresh, services: Services) -> Services {
                let ($($fresh,)+) = fresh;
                $(let services = services.with_shared($fresh.clone());)+
                services
            }

            fn of(fresh: &Self::Fresh) -> Self::Ref<'_> {
                let ($($fresh,)+) = fresh;
                ($(&**$fresh,)+)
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
pub trait SymbolicContext: Context {
    /// Each request context, as a prover makes it fresh: shared, as the
    /// services it is provided with hold it.
    type Fresh;

    /// Hand each request context to `visitor`, in the order declared.
    fn each<V: EachSymbolicContext>(visitor: &mut V);

    /// Each request context, made by `make`, in the order declared.
    fn fresh(make: &mut impl MakeContext) -> Self::Fresh;

    /// `services`, with each of `fresh` provided.
    fn provide(fresh: &Self::Fresh, services: Services) -> Services;

    /// `fresh`, as a handler reads it.
    fn of(fresh: &Self::Fresh) -> Self::Ref<'_>;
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
    type Fresh = ();

    fn each<V: EachSymbolicContext>(_: &mut V) {}

    fn fresh(_: &mut impl MakeContext) {}

    fn provide((): &(), services: Services) -> Services {
        services
    }

    fn of((): &()) {}
}

impl<T: RequestContext + Symbolic> SymbolicContext for T {
    type Fresh = Rc<T>;

    fn each<V: EachSymbolicContext>(visitor: &mut V) {
        visitor.context::<T>();
    }

    fn fresh(make: &mut impl MakeContext) -> Rc<T> {
        Rc::new(make.make())
    }

    fn provide(fresh: &Rc<T>, services: Services) -> Services {
        services.with_shared(fresh.clone())
    }

    fn of(fresh: &Rc<T>) -> &T {
        fresh
    }
}
