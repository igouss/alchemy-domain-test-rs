//! A value of a type only the code that made it knows: an event, a command,
//! a state, a reply.

use crate::Message;
use crate::vault::{Seal, SubjectShredded, Vault};
use std::any::Any;
use std::fmt;
use std::rc::Rc;

/// What every message is to the dynamic layer: printed, compared, tagged and
/// handed back to the code that knows its type.
trait Erased: Any + fmt::Debug {
    /// Of the same type, and equal.
    fn eq_dyn(&self, other: &dyn Erased) -> bool;
    fn tag(&self) -> &str;
    fn as_any(&self) -> &dyn Any;
    fn as_any_mut(&mut self) -> &mut dyn Any;
    fn clone_rc(&self) -> Rc<dyn Erased>;
    /// A copy of its own with every value still plain sealed ([`Message::seal`]).
    fn sealed(&self, seal: &mut Seal) -> Rc<dyn Erased>;
    /// Seal every value still plain in place ([`Message::seal`]).
    fn seal_in_place(&mut self, seal: &mut Seal);
    /// [`Message::unsealed`].
    fn unsealed(&self) -> Option<&str>;
    fn fmt_code(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result;
}

impl<T: Message> Erased for T {
    fn eq_dyn(&self, other: &dyn Erased) -> bool {
        other.as_any().downcast_ref::<T>() == Some(self)
    }
    fn tag(&self) -> &str {
        Message::tag(self)
    }
    fn as_any(&self) -> &dyn Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn Any {
        self
    }
    fn clone_rc(&self) -> Rc<dyn Erased> {
        Rc::new(self.clone())
    }
    fn sealed(&self, seal: &mut Seal) -> Rc<dyn Erased> {
        let mut sealed = self.clone();
        Message::seal(&mut sealed, seal);
        Rc::new(sealed)
    }
    fn seal_in_place(&mut self, seal: &mut Seal) {
        Message::seal(self, seal);
    }
    fn unsealed(&self) -> Option<&str> {
        Message::unsealed(self)
    }
    fn fmt_code(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Message::fmt_code(self, f)
    }
}

/// A [`Message`] of any type: an event, a command, a rejection, a reply, a
/// state. Cheap to clone (it is shared); equal to another of the same type
/// that is `==`; printed as the message is (`{:?}` and `{:#?}` alike);
/// named by its [`tag`](Self::tag).
#[derive(Clone)]
pub struct Val(Rc<dyn Erased>);

impl Val {
    /// The value, erased.
    #[must_use]
    pub fn new<T: Message>(value: T) -> Val {
        Val(Rc::new(value))
    }

    /// `()`: the state of a block that keeps none.
    #[must_use]
    pub fn unit() -> Val {
        Val::new(())
    }

    /// The value, when it is a `T`.
    #[must_use]
    pub fn downcast_ref<T: 'static>(&self) -> Option<&T> {
        self.as_any().downcast_ref()
    }

    pub(crate) fn as_any(&self) -> &dyn Any {
        self.0.as_any()
    }

    pub(crate) fn code(&self) -> impl fmt::Debug + fmt::Display + '_ {
        fmt::from_fn(|f| self.0.fmt_code(f))
    }

    /// Its message's tag ([`Message::tag`]).
    #[must_use]
    pub fn tag(&self) -> &str {
        self.0.tag()
    }

    /// The subject of the first value it holds that is still plain, if any
    /// ([`Message::unsealed`]).
    pub(crate) fn unsealed(&self) -> Option<&str> {
        self.0.unsealed()
    }

    /// Seal every value it holds that is still plain against `vault`
    /// ([`Message::seal`], upstream's `settle`): in place when nothing else
    /// shares it, else on a copy of its own, made only when one is.
    pub(crate) fn seal_in(&mut self, vault: &Vault) -> (Vec<String>, Result<(), SubjectShredded>) {
        if self.unsealed().is_none() {
            return (Vec::new(), Ok(()));
        }
        let mut seal = Seal::in_vault(vault);
        if let Some(inner) = Rc::get_mut(&mut self.0) {
            inner.seal_in_place(&mut seal);
        } else {
            self.0 = self.0.sealed(&mut seal);
        }
        seal.finish()
    }

    /// What tells a command apart from another sent under the same id of its
    /// caller's (upstream's `Vault.commandFingerprint`): plain values are
    /// bound to their plaintext and subject key generation, while already-sealed
    /// values count by their subject alone.
    pub(crate) fn fingerprint_in(
        &self,
        vault: &Vault,
    ) -> (Val, Vec<String>, Result<(), SubjectShredded>) {
        let mut seal = Seal::counting_in(vault);
        let value = Val(self.0.sealed(&mut seal));
        let (subjects, result) = seal.finish();
        (value, subjects, result)
    }

    /// The value to change, when it is a `T`: in place when nothing else
    /// shares it, else on a copy of its own (made once).
    pub fn make_mut<T: Message>(&mut self) -> Option<&mut T> {
        if !self.as_any().is::<T>() {
            return None;
        }
        if Rc::get_mut(&mut self.0).is_none() {
            self.0 = self.0.clone_rc();
        }
        Rc::get_mut(&mut self.0).and_then(|value| value.as_any_mut().downcast_mut())
    }
}

impl PartialEq for Val {
    fn eq(&self, other: &Val) -> bool {
        self.0.eq_dyn(&*other.0)
    }
}

impl fmt::Debug for Val {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&*self.0, f)
    }
}

#[cfg(test)]
mod tests {
    use super::Val;

    #[derive(Clone, Debug, PartialEq, alchemy_domain_derive::Message)]
    enum Happened {
        Opened,
        Deposited { amount: i64 },
    }

    #[test]
    fn values_compare_by_type_and_value() {
        let five = Val::new(Happened::Deposited { amount: 5 });
        assert_eq!(five, Val::new(Happened::Deposited { amount: 5 }));
        assert_ne!(five, Val::new(Happened::Opened));
        assert_ne!(five, Val::new(5_i64));
        assert_eq!(five.tag(), "Deposited");
        assert_eq!(format!("{five:?}"), "Deposited { amount: 5 }");
        assert_eq!(five.code().to_string(), "Happened::Deposited { amount: 5 }");
        assert_eq!(format!("{five:#?}"), format!("{:#?}", Happened::Deposited { amount: 5 }));
    }

    #[test]
    fn a_value_changes_in_place_unless_shared() {
        let mut state = Val::new(1_i64);
        let at = state.make_mut::<i64>().map(std::ptr::from_mut);
        if let Some(n) = state.make_mut::<i64>() {
            *n += 1;
        }
        assert_eq!(state.make_mut::<i64>().map(std::ptr::from_mut), at);
        let before = state.clone();
        if let Some(n) = state.make_mut::<i64>() {
            *n += 1;
        }
        assert_eq!(before, Val::new(2_i64));
        assert_eq!(state, Val::new(3_i64));
        assert!(state.make_mut::<String>().is_none());
    }
}
