//! How an entry point names a block of the model.

use super::Name;
use std::any::TypeId;

/// A block as an entry point names it: a typed one by its Rust type (`when`,
/// `send`, `view::<V>`), a dynamic one by its name. A name finds only a
/// block declared without a type.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Key {
    Type(TypeId),
    Named(Name),
}

impl Key {
    /// The key of the type `T`.
    pub fn of<T: 'static>() -> Key {
        Key::Type(TypeId::of::<T>())
    }

    /// The key a block declared with this name and type is found by.
    pub fn of_spec(name: &Name, ty: Option<TypeId>) -> Key {
        ty.map_or_else(|| Key::Named(name.clone()), Key::Type)
    }

    /// Whether it finds the block declared with this name and type.
    pub fn finds(&self, name: &Name, ty: Option<TypeId>) -> bool {
        match self {
            Key::Type(id) => ty == Some(*id),
            Key::Named(wanted) => ty.is_none() && wanted == name,
        }
    }
}

/// A service as commands are given it: a typed one by its Rust type, one a
/// model defined at run time provides by its name.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ServiceKey {
    Type(TypeId),
    Named(Name),
}

impl ServiceKey {
    /// The key of the service of type `T`.
    #[must_use]
    pub fn of<T: 'static>() -> ServiceKey {
        ServiceKey::Type(TypeId::of::<T>())
    }
}
