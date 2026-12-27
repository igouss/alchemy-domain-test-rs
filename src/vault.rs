//! Sealed values and the story's vault (upstream's Vault.ts): a value
//! sealed under one subject's key. `decide`, `evolve`, views and
//! projections carry it and cannot read it; the vault opens it where it is
//! served, and shredding a subject's key leaves every copy of what was sealed
//! for them unreadable, without changing a stored event.
//!
//! A story's vault is upstream's `VaultTest`: it encrypts nothing, so the
//! same value always seals the same way, and a story expects it with
//! [`Sealed::in_test`].
//!
//! # Examples
//!
//! A customer's address, sent plain, stored sealed, served until their key
//! is shredded:
//!
//! ```
//! # use alchemy_domain_test::prelude::*;
//! # use people_domain::{ContactDetails, ContactEvent, CurrentActor, CustomerAddress, OfCustomer, SetAddress, people};
//! use alchemy_domain_test::vault::{Sealed, Vault};
//!
//! #[story]
//! fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     let contact = ContactDetails::at("c-1");
//!     Story::new()
//!         .provide(CurrentActor::Customer("c-1"))
//!         .when(SetAddress { customer_id: "c-1", address: Sealed::plain("c-1", "1 Main St") })
//!         .then(&contact, [ContactEvent::AddressSet { address: Sealed::in_test("c-1", "1 Main St") }])
//!         .query(CustomerAddress, OfCustomer { customer_id: "c-1" }, Some("1 Main St"))
//!         .shred("c-1")
//!         .query(CustomerAddress, OfCustomer { customer_id: "c-1" }, None)
//!         .check_on(&InMemory::new(people()?));
//!
//!     let sealed: Sealed<String> = Sealed::in_test("c-1", "1 Main St");
//!     assert_eq!(Vault::default().open(&sealed), Some("1 Main St".to_string()));
//!     Ok(())
//! }
//! ```

use crate::block::Name;
use crate::dynamic::Val;
use std::collections::BTreeSet;
use std::fmt;

/// A value sealed under one subject's key (upstream's `Sealed`). It names the
/// subject and holds the value, which only the vault reads: [`Ask::open`]
/// where a query serves it, [`Effects::open`] in a policy or a saga.
///
/// A client sends a value to be sealed with [`Sealed::plain`] in a command,
/// and the runtime seals it as the command arrives, before anything is
/// stored: every value a command holds, in whichever field (a
/// [`Message`](crate::Message) visits them all). An event that holds one
/// still plain, made any other way, is never stored.
///
/// Two sealed values are equal when they are held alike, for one subject,
/// and hold equal values; in a command's fingerprint, the subject alone
/// counts.
///
/// See [the module's example](crate::vault#examples).
///
/// [`Ask::open`]: crate::query::Ask::open
/// [`Effects::open`]: crate::Effects::open
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Sealed<T> {
    subject: String,
    state: SealedState<T>,
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum SealedState<T> {
    /// Made with [`Sealed::plain`], and not yet through a command.
    Plain(T),
    /// Sealed by the story's vault, which encrypts nothing.
    Clear(T),
    /// Counted by its subject alone, in the fingerprint of a command sent
    /// under an id of its caller's (upstream's `Vault.withoutSealed`): a
    /// value sealed afresh on each send never tells two sends apart.
    Counted,
}

impl<T> Sealed<T> {
    /// A value to be sealed for `subject`: plain until a command carries it
    /// into the model, which seals it before anything is stored. The value
    /// is anything that converts into `T`, so a story writes
    /// `Sealed::plain("c-1", "1 Main St")` for a `Sealed<String>`; where nothing
    /// says what `T` is, name it: `Sealed::<i64>::plain("c-1", 1)`.
    #[must_use]
    pub fn plain(subject: impl Into<String>, value: impl Into<T>) -> Self {
        Sealed { subject: subject.into(), state: SealedState::Plain(value.into()) }
    }

    /// The value as a story's vault seals it for `subject`, for a story to
    /// expect (upstream's `sealedInTest`). The value converts as
    /// [`plain`](Self::plain)'s does.
    #[must_use]
    pub fn in_test(subject: impl Into<String>, value: impl Into<T>) -> Self {
        Sealed { subject: subject.into(), state: SealedState::Clear(value.into()) }
    }

    /// Whose key it is sealed under, such as a customer's id.
    #[must_use]
    pub fn subject(&self) -> &str {
        &self.subject
    }

    /// Whether it is still plain: made with [`plain`](Self::plain), and not yet
    /// through a command.
    #[must_use]
    pub fn is_plain(&self) -> bool {
        matches!(self.state, SealedState::Plain(_))
    }
}

/// `Sealed { subject: "c-1", plain: .. }`, or `clear` once the story's vault
/// sealed it: that vault encrypts nothing, so a report shows the value.
impl<T: fmt::Debug> fmt::Debug for Sealed<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fmt_holding(f, |out, held, value| {
            out.field(held, value);
        })
    }
}

impl<T> Sealed<T> {
    fn fmt_holding(
        &self,
        f: &mut fmt::Formatter<'_>,
        format: impl FnOnce(&mut fmt::DebugStruct<'_, '_>, &str, &T),
    ) -> fmt::Result {
        let mut out = f.debug_struct("Sealed");
        out.field("subject", &self.subject);
        match &self.state {
            SealedState::Plain(value) => format(&mut out, "plain", value),
            SealedState::Clear(value) => format(&mut out, "clear", value),
            SealedState::Counted => {}
        }
        out.finish()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SealMode {
    Clear,
    Counted,
}

/// What seals the values a command carries to be sealed, as the command
/// arrives: the runtime hands one to [`Message::seal`](crate::Message::seal),
/// and nothing else can make one. See [the module's example](crate::vault#examples).
#[derive(Debug)]
pub struct Seal(SealMode);

impl Seal {
    pub(crate) fn new() -> Self {
        Seal(SealMode::Clear)
    }

    /// What makes a command's fingerprint: each value it carries sealed
    /// counts by its subject alone.
    pub(crate) fn counting() -> Self {
        Seal(SealMode::Counted)
    }
}

/// The story's vault (upstream's `VaultTest`): it seals by keeping the value
/// as it is, and remembers which subjects' keys were shredded.
/// See [the module's example](crate::vault#examples).
#[derive(Clone, Debug, Default)]
pub struct Vault {
    shredded: BTreeSet<String>,
}

impl Vault {
    /// The value inside: `None` once its subject's key is shredded. A value
    /// still plain opens as it is.
    #[must_use]
    pub fn open<T: Clone>(&self, sealed: &Sealed<T>) -> Option<T> {
        match &sealed.state {
            SealedState::Plain(value) => Some(value.clone()),
            SealedState::Clear(value) => {
                (!self.is_shredded(sealed.subject.as_str())).then(|| value.clone())
            }
            // A fingerprint holds nothing to open.
            SealedState::Counted => None,
        }
    }

    /// Whether a subject's key was shredded.
    #[must_use]
    pub fn is_shredded(&self, subject: &str) -> bool {
        self.shredded.contains(subject)
    }

    /// Remove a subject's key: everything sealed for them stays where it is,
    /// and no longer opens. A subject sealed for again stays shredded, as in
    /// upstream's `VaultTest`.
    pub(crate) fn shred(&mut self, subject: &str) {
        self.shredded.insert(subject.to_string());
    }
}

/// A sealed value is one value: sealing it seals it whole (one already
/// sealed stays as it is), and what it holds is never visited.
impl<T: crate::Message> crate::Message for Sealed<T> {
    fn tag(&self) -> &'static str {
        "Sealed"
    }
    fn seal(&mut self, seal: &mut Seal) {
        self.state = match (seal.0, std::mem::replace(&mut self.state, SealedState::Counted)) {
            (SealMode::Counted, _) | (SealMode::Clear, SealedState::Counted) => {
                SealedState::Counted
            }
            (SealMode::Clear, SealedState::Plain(value) | SealedState::Clear(value)) => {
                SealedState::Clear(value)
            }
        };
    }
    fn unsealed(&self) -> Option<&str> {
        self.is_plain().then_some(self.subject.as_str())
    }
    fn fmt_code(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.fmt_holding(f, |out, held, value| {
            out.field(held, &crate::message::value::code(value));
        })
    }
}

/// An event on its way to be stored that holds a value still plain:
/// upstream's `Unsealed` (Vault.ts), a defect of whatever recorded it. A
/// value made with [`Sealed::plain`] is sealed when a command carries it in;
/// one that reaches an event any other way is never stored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Unsealed {
    event: Name,
    subject: String,
}

impl Unsealed {
    pub(crate) fn check(events: &[Val]) -> Result<(), Unsealed> {
        events.iter().try_for_each(|event| match event.unsealed() {
            Some(subject) => {
                Err(Unsealed { event: Name::new(event.tag()), subject: subject.to_string() })
            }
            None => Ok(()),
        })
    }
}

/// As upstream's Story prints the defect (`String(defect)`): its tag, then its message.
impl fmt::Display for Unsealed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Unsealed: {} holds a value for {} that was never sealed: seal it with the Vault, or send it in a command",
            self.event, self.subject
        )
    }
}
