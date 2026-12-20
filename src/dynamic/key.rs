//! How an entry point names a block of the model.

use crate::Block;
use crate::block::Name;
use crate::message::short_type_name;
use crate::query::Query;
use std::any::TypeId;
use std::fmt;
use std::hash::{Hash, Hasher};

/// A block as an entry point names it, or a service as commands are given it: a typed one by its
/// Rust type (its `NAME`, or a service's type name, names it in reports), one of a model defined
/// at run time by its name. A name finds only a block declared without a type: a typed key and
/// a named one are never equal. Its `Debug` and `Display` forms are its name.
#[derive(Clone)]
pub enum Key {
    /// A block or service lowered from a Rust type.
    Typed {
        /// Its name, as reports show it.
        name: Name,
        /// The Rust type it was lowered from.
        ty: TypeId,
    },
    /// A block or service declared at run time by its name.
    Named(Name),
}

impl Key {
    pub(crate) fn of<B: Block + 'static>() -> Key {
        Key::Typed { name: Name::of_static(B::NAME), ty: TypeId::of::<B>() }
    }

    /// The key a block declared with this name and type is found by.
    pub(crate) fn of_spec(name: &Name, ty: Option<TypeId>) -> Key {
        match ty {
            Some(ty) => Key::Typed { name: name.clone(), ty },
            None => Key::Named(name.clone()),
        }
    }

    /// The block named `name` of a model defined at run time: never a typed one.
    pub fn named(name: impl Into<Name>) -> Key {
        Key::Named(name.into())
    }

    pub(crate) fn service<T: 'static>() -> Key {
        Key::Typed { name: Name::of_static(short_type_name::<T>()), ty: TypeId::of::<T>() }
    }

    /// The query `Q`.
    #[must_use]
    pub fn query<Q: Query>() -> Key {
        Key::of::<Q>()
    }

    /// Its name, as reports show it: a typed block's `NAME`, or the name given at run time.
    #[must_use]
    pub fn name(&self) -> &Name {
        match self {
            Key::Typed { name, .. } | Key::Named(name) => name,
        }
    }

    /// The Rust type it was lowered from, if any.
    #[must_use]
    pub(crate) fn ty(&self) -> Option<TypeId> {
        match self {
            Key::Typed { ty, .. } => Some(*ty),
            Key::Named(_) => None,
        }
    }

    /// Whether it is the block of type `T`.
    #[must_use]
    pub fn is<T: 'static>(&self) -> bool {
        matches!(self, Key::Typed { ty, .. } if *ty == TypeId::of::<T>())
    }
}

impl PartialEq for Key {
    fn eq(&self, other: &Key) -> bool {
        match (self, other) {
            (Key::Typed { ty: a, .. }, Key::Typed { ty: b, .. }) => a == b,
            (Key::Named(a), Key::Named(b)) => a == b,
            _ => false,
        }
    }
}

impl Eq for Key {}

impl Hash for Key {
    fn hash<H: Hasher>(&self, state: &mut H) {
        std::mem::discriminant(self).hash(state);
        match self {
            Key::Typed { ty, .. } => ty.hash(state),
            Key::Named(name) => name.hash(state),
        }
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}
