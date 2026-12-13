//! The request contexts a command declares, as a proof makes them: any value of each type.

use super::Shown;
use crate::RequestContext;
use crate::Symbolic;
use crate::context::ContextKey;
use crate::model::Services;
use crate::prove::ContextValue;
use crate::prove::prover::{EachSymbolicContext, MakeContext, SymbolicContext};
use std::any::Any;
use std::rc::Rc;

/// Each request context `X` declares, as a proof makes it.
pub(crate) fn contexts<X: SymbolicContext>() -> Vec<Context> {
    struct Each(Vec<Context>);
    impl EachSymbolicContext for Each {
        fn context<T: RequestContext + Symbolic>(&mut self) {
            self.0.push(Context::of::<T>());
        }
    }
    let mut each = Each(Vec::new());
    X::each(&mut each);
    each.0
}

/// A request context a command declares: any value of its type, made fresh.
pub(crate) struct Context {
    pub(crate) of: ContextKey,
    alone: fn(&str) -> Rc<dyn Shown>,
    put: fn(Services, Rc<dyn Any>) -> Services,
}

impl Context {
    fn of<T: RequestContext + Symbolic>() -> Context {
        Context {
            of: ContextKey::of::<T>(),
            alone: |name| Rc::new(T::fresh(name)),
            put: |services, value| match value.downcast::<T>() {
                Ok(value) => services.with_shared(value),
                Err(_) => services,
            },
        }
    }

    /// A fresh one alone: for a rule a lock reads.
    pub(crate) fn alone(&self) -> Rc<dyn Shown> {
        (self.alone)(&symbol(&self.of))
    }

    /// The services with `value`, one made [`alone`](Self::alone), added.
    pub(crate) fn with_value(&self, services: Services, value: Rc<dyn Shown>) -> Services {
        (self.put)(services, value)
    }
}

fn symbol(of: &ContextKey) -> String {
    format!("cx.{}", of.name())
}

pub(crate) struct FreshContexts;

impl MakeContext for FreshContexts {
    fn make<T: RequestContext + Symbolic>(&mut self) -> T {
        T::fresh(&symbol(&ContextKey::of::<T>()))
    }
}

/// Keeps each request context as a counterexample shows it: for the
/// concrete values of a path's model.
#[derive(Default)]
pub(crate) struct ShownContexts(pub(crate) Vec<ContextValue>);

impl MakeContext for ShownContexts {
    fn make<T: RequestContext + Symbolic>(&mut self) -> T {
        let value: T = FreshContexts.make();
        let name = ContextKey::of::<T>().name().to_string();
        self.0.push(ContextValue { name, value: crate::message::value::code(&value).to_string() });
        value
    }
}
