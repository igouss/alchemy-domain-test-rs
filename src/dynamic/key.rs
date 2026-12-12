//! How an entry point names a block of the model.

use crate::aggregate::Command;
use crate::block::Name;
use crate::query::Query;
use std::any::TypeId;
use std::fmt;
use std::hash::{Hash, Hasher};

/// A block as an entry point names it: a typed one by its Rust type (its
/// `NAME` names it in reports), one of a model defined at run time by its
/// name. A name finds only a block declared without a type: a typed key and
/// a named one are never equal. Its `Debug` and `Display` forms are its name.
#[derive(Clone)]
pub struct Key {
    pub(crate) name: Name,
    pub(crate) ty: Option<TypeId>,
}

impl Key {
    /// The block of type `T`, whose `NAME` is `name`.
    pub(crate) fn of<T: 'static>(name: &'static str) -> Key {
        Key { name: Name::of_static(name), ty: Some(TypeId::of::<T>()) }
    }

    /// The key a block declared with this name and type is found by.
    pub(crate) fn of_spec(name: &Name, ty: Option<TypeId>) -> Key {
        Key { name: name.clone(), ty }
    }

    /// The block named `name` of a model defined at run time: never a typed one.
    pub fn named(name: impl Into<Name>) -> Key {
        Key { name: name.into(), ty: None }
    }

    /// The command `C`.
    #[must_use]
    pub fn command<C: Command>() -> Key {
        Key::of::<C>(C::NAME)
    }

    /// The query `Q`.
    #[must_use]
    pub fn query<Q: Query>() -> Key {
        Key::of::<Q>(Q::NAME)
    }

    /// Its name, as reports show it: a typed block's `NAME`, or the name given at run time.
    #[must_use]
    pub fn name(&self) -> &Name {
        &self.name
    }

    /// Whether it is the block of type `T`.
    #[must_use]
    pub fn is<T: 'static>(&self) -> bool {
        self.ty == Some(TypeId::of::<T>())
    }

    /// What tells it apart: its type, or the name of an untyped one.
    fn identity(&self) -> (Option<TypeId>, Option<&Name>) {
        (self.ty, self.ty.is_none().then_some(&self.name))
    }
}

impl PartialEq for Key {
    fn eq(&self, other: &Key) -> bool {
        self.identity() == other.identity()
    }
}

impl Eq for Key {}

impl Hash for Key {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.identity().hash(state);
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}

/// A service as commands are given it: a typed one by its Rust type, one a
/// model defined at run time provides by its name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ServiceKey {
    /// A typed service, by its Rust type.
    Type(TypeId),
    /// A service a model defined at run time provides, by its name.
    Named(Name),
}

impl ServiceKey {
    /// The key of the service of type `T`.
    #[must_use]
    pub fn of<T: 'static>() -> ServiceKey {
        ServiceKey::Type(TypeId::of::<T>())
    }
}
